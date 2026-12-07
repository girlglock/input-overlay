#include "ui.h"

#include "RmlUi_Include_GL3.h"
#define GLFW_INCLUDE_NONE
#include "RmlUi_Platform_GLFW.h"
#include "RmlUi_Renderer_GL3.h"
#include <GLFW/glfw3.h>

#if defined(__linux__)
//glfw-wayland-move.c
extern "C" void io_wayland_start_move(GLFWwindow* window);
extern "C" void io_wayland_start_resize(GLFWwindow* window, int edges);
#endif

#include <RmlUi/Core.h>
#include <RmlUi/Core/Elements/ElementFormControl.h>
#include <RmlUi/Core/Elements/ElementFormControlSelect.h>

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <limits>
#include <memory>
#include <unordered_map>
#include <vector>

static ui_host g_host = {};
static std::deque<ui_event> g_events;
static bool g_gl_loaded = false;
static bool g_wayland = false;

static constexpr double MIN_FRAME_TIME = 1.0 / 60.0;
static GLFWwindow* g_cursor_window = nullptr;

//glfwTerminate clears every cursor in ui_shutdown
static std::unordered_map<int, GLFWcursor*> g_cursors;

static GLFWcursor* Cursor(int shape)
{
	auto it = g_cursors.find(shape);

	if (it != g_cursors.end())
		return it->second;

	return g_cursors[shape] = glfwCreateStandardCursor(shape);
}

static void PushEvent(int window, int kind, int value, Rml::Element* element)
{
	ui_event ev = {};

	ev.window = window;
	ev.kind = kind;
	ev.value = value;

	while (element && element->GetId().empty())
		element = element->GetParentNode();

	if (element)
	{
		const Rml::String& id = element->GetId();
		size_t length = std::min(id.size(), sizeof(ev.id) - 1);

		memcpy(ev.id, id.data(), length);
	}

	g_events.push_back(ev);
}

class HostFileInterface : public Rml::FileInterface {
	struct Handle {
		const uint8_t* data;
		size_t len;
		size_t pos;
	};

public:
	Rml::FileHandle Open(const Rml::String& path) override
	{
		const uint8_t* data = nullptr;
		size_t len = 0;

		if (!g_host.read_file || !g_host.read_file(path.c_str(), &data, &len))
			return 0;

		return reinterpret_cast<Rml::FileHandle>(new Handle{data, len, 0});
	}

	void Close(Rml::FileHandle file) override
	{
		Handle* handle = reinterpret_cast<Handle*>(file);

		g_host.release_file(handle->data, handle->len);
		delete handle;
	}

	size_t Read(void* buffer, size_t size, Rml::FileHandle file) override
	{
		Handle* handle = reinterpret_cast<Handle*>(file);
		size_t count = std::min(size, handle->len - handle->pos);

		memcpy(buffer, handle->data + handle->pos, count);
		handle->pos += count;

		return count;
	}

	bool Seek(Rml::FileHandle file, long offset, int origin) override
	{
		Handle* handle = reinterpret_cast<Handle*>(file);
		long base = origin == SEEK_SET ? 0 : origin == SEEK_CUR ? long(handle->pos) : long(handle->len);
		long target = base + offset;

		if (target < 0 || size_t(target) > handle->len)
			return false;

		handle->pos = size_t(target);

		return true;
	}

	size_t Tell(Rml::FileHandle file) override { return reinterpret_cast<Handle*>(file)->pos; }
	size_t Length(Rml::FileHandle file) override { return reinterpret_cast<Handle*>(file)->len; }
};

class HostSystemInterface : public Rml::SystemInterface {
public:
	double GetElapsedTime() override { return glfwGetTime(); }

	void SetMouseCursor(const Rml::String& name) override
	{
		if (!g_cursor_window)
			return;

		int shape = 0;

		if (name == "pointer")
			shape = GLFW_HAND_CURSOR;
		else if (name == "text")
			shape = GLFW_IBEAM_CURSOR;
		else if (name == "move")
			shape = GLFW_RESIZE_ALL_CURSOR;
		glfwSetCursor(g_cursor_window, shape ? Cursor(shape) : nullptr);
	}

	void SetClipboardText(const Rml::String& text) override { glfwSetClipboardString(nullptr, text.c_str()); }

	void GetClipboardText(Rml::String& text) override
	{
		const char* s = glfwGetClipboardString(nullptr);

		text = s ? s : "";
	}
};

static HostFileInterface g_file_interface;
static HostSystemInterface g_system_interface;

class UiRenderer : public RenderInterface_GL3 {
public:
	Rml::TextureHandle LoadTexture(Rml::Vector2i& dimensions, const Rml::String& source) override
	{
		uint8_t* rgba = nullptr;
		size_t len = 0;
		int width = 0, height = 0;

		if (!g_host.load_image || !g_host.load_image(source.c_str(), &rgba, &len, &width, &height))
		{
			Rml::Log::Message(Rml::Log::LT_WARNING, "Could not load image '%s'", source.c_str());

			return 0;
		}

		dimensions = {width, height};

		Rml::TextureHandle handle = GenerateTexture({reinterpret_cast<const Rml::byte*>(rgba), len}, dimensions);

		g_host.free_image(rgba, len);

		return handle;
	}
};

struct UiWindow;
static std::vector<std::unique_ptr<UiWindow>> g_windows;
static int g_next_window_id = 1;

class WindowListener : public Rml::EventListener {
public:
	UiWindow* window = nullptr;

	void ProcessEvent(Rml::Event& event) override;
};

struct UiWindow {
	int id = 0;
	GLFWwindow* glfw = nullptr;
	std::unique_ptr<UiRenderer> renderer;
	Rml::Context* context = nullptr;
	Rml::ElementDocument* document = nullptr;
	WindowListener listener;
	bool resizable = false;
	bool dims_dirty = true;

	bool needs_render = true;
	double render_due = std::numeric_limits<double>::infinity();
	double last_render = -1.0;
	int modifiers = 0;

	bool dragging = false;
	double drag_x = 0, drag_y = 0;

	int hover_edges = 0;
	int resize_edges = 0;
	double resize_cursor_x = 0, resize_cursor_y = 0;
	int resize_x = 0, resize_y = 0, resize_width = 0, resize_height = 0;

	//when a [data-keep-visible] elem needs more space
	int min_height = 0;
};

static constexpr int EDGE_LEFT = 1, EDGE_RIGHT = 2, EDGE_TOP = 4, EDGE_BOTTOM = 8;
static constexpr int RESIZE_BORDER = 5;
static constexpr int MIN_WIDTH = 300, MIN_HEIGHT = 300;

//0 when moving the window manually
static bool StartCompositorMove(GLFWwindow* glfw)
{
#if defined(__linux__)
	if (g_wayland)
	{
		io_wayland_start_move(glfw);

		return true;
	}
#endif

	return false;
}

//0 when resising the window manually
static bool StartCompositorResize(GLFWwindow* glfw, int edges)
{
#if defined(__linux__)
	if (g_wayland)
	{
		int xdg_edges = 0;

		if (edges & EDGE_TOP)
			xdg_edges |= 1;

		if (edges & EDGE_BOTTOM)
			xdg_edges |= 2;

		if (edges & EDGE_LEFT)
			xdg_edges |= 4;

		if (edges & EDGE_RIGHT)
			xdg_edges |= 8;

		io_wayland_start_resize(glfw, xdg_edges);

		return true;
	}
#endif

	return false;
}

void WindowListener::ProcessEvent(Rml::Event& event)
{
	Rml::Element* target = event.GetTargetElement();

	switch (event.GetId())
	{
	case Rml::EventId::Click: PushEvent(window->id, UI_EVENT_CLICK, 0, target); break;
	case Rml::EventId::Change: PushEvent(window->id, UI_EVENT_CHANGE, 0, target); break;
	case Rml::EventId::Blur: PushEvent(window->id, UI_EVENT_BLUR, 0, target); break;

	case Rml::EventId::Mousedown:
		if (event.GetParameter<int>("button", 0) != 0 || window->hover_edges)
			break;

		for (Rml::Element* e = target; e; e = e->GetParentNode())
		{
			if (e->GetTagName() == "button")
				break;

			if (e->HasAttribute("data-drag-region"))
			{
				if (!StartCompositorMove(window->glfw))
				{
					window->dragging = true;
					glfwGetCursorPos(window->glfw, &window->drag_x, &window->drag_y);
				}

				break;
			}
		}

		break;

	default: break;
	}
}

static UiWindow* FindWindow(int id)
{
	for (auto& w : g_windows)
		if (w->id == id)
			return w.get();

	return nullptr;
}

static UiWindow* FromGlfw(GLFWwindow* glfw)
{
	return static_cast<UiWindow*>(glfwGetWindowUserPointer(glfw));
}

static int EdgesAt(UiWindow* w, double x, double y)
{
	if (!w->resizable)
		return 0;

	int width, height;

	glfwGetWindowSize(w->glfw, &width, &height);

	int edges = 0;

	if (x < RESIZE_BORDER)
		edges |= EDGE_LEFT;
	else if (x >= width - RESIZE_BORDER)
		edges |= EDGE_RIGHT;
	if (y < RESIZE_BORDER)
		edges |= EDGE_TOP;
	else if (y >= height - RESIZE_BORDER)
		edges |= EDGE_BOTTOM;
	return edges;
}

static void SetEdgeCursor(UiWindow* w, int edges)
{
	int shape = 0;

	if ((edges & (EDGE_LEFT | EDGE_TOP)) == (EDGE_LEFT | EDGE_TOP) || (edges & (EDGE_RIGHT | EDGE_BOTTOM)) == (EDGE_RIGHT | EDGE_BOTTOM))
		shape = GLFW_RESIZE_NWSE_CURSOR;
	else if ((edges & (EDGE_RIGHT | EDGE_TOP)) == (EDGE_RIGHT | EDGE_TOP) || (edges & (EDGE_LEFT | EDGE_BOTTOM)) == (EDGE_LEFT | EDGE_BOTTOM))
		shape = GLFW_RESIZE_NESW_CURSOR;
	else if (edges & (EDGE_LEFT | EDGE_RIGHT))
		shape = GLFW_RESIZE_EW_CURSOR;
	else if (edges & (EDGE_TOP | EDGE_BOTTOM))
		shape = GLFW_RESIZE_NS_CURSOR;
	glfwSetCursor(w->glfw, shape ? Cursor(shape) : nullptr);
}

static void SetupCallbacks(GLFWwindow* glfw)
{
	glfwSetKeyCallback(glfw, [](GLFWwindow* gw, int key, int, int action, int mods) {
		UiWindow* w = FromGlfw(gw);

		w->needs_render = true;
		w->modifiers = mods;
		g_cursor_window = gw;

		if (action == GLFW_PRESS)
			PushEvent(w->id, UI_EVENT_KEY_DOWN, key, nullptr);

		RmlGLFW::ProcessKeyCallback(w->context, key, action, mods);
	});

	glfwSetCharCallback(glfw, [](GLFWwindow* gw, unsigned int codepoint) {
		FromGlfw(gw)->needs_render = true;
		RmlGLFW::ProcessCharCallback(FromGlfw(gw)->context, codepoint);
	});

	glfwSetCursorEnterCallback(glfw, [](GLFWwindow* gw, int entered) {
		UiWindow* w = FromGlfw(gw);

		w->needs_render = true;

		if (entered)
			g_cursor_window = gw;

		RmlGLFW::ProcessCursorEnterCallback(w->context, entered);
	});

	glfwSetCursorPosCallback(glfw, [](GLFWwindow* gw, double x, double y) {
		UiWindow* w = FromGlfw(gw);

		w->needs_render = true;
		g_cursor_window = gw;

		if (!w->resize_edges && !w->dragging)
		{
			int edges = EdgesAt(w, x, y);

			if (edges != w->hover_edges || edges)
				SetEdgeCursor(w, edges);

			w->hover_edges = edges;
		}

		RmlGLFW::ProcessCursorPosCallback(w->context, gw, x, y, w->modifiers);
	});

	glfwSetMouseButtonCallback(glfw, [](GLFWwindow* gw, int button, int action, int mods) {
		UiWindow* w = FromGlfw(gw);

		w->needs_render = true;
		w->modifiers = mods;
		g_cursor_window = gw;

		if (action == GLFW_PRESS && button == GLFW_MOUSE_BUTTON_LEFT && w->hover_edges)
		{
			if (StartCompositorResize(gw, w->hover_edges))
				return;

			double x, y;
			int window_x, window_y;

			glfwGetCursorPos(gw, &x, &y);
			glfwGetWindowPos(gw, &window_x, &window_y);
			w->resize_edges = w->hover_edges;
			w->resize_cursor_x = window_x + x;
			w->resize_cursor_y = window_y + y;
			w->resize_x = window_x;
			w->resize_y = window_y;
			glfwGetWindowSize(gw, &w->resize_width, &w->resize_height);

			return;
		}

		if (action == GLFW_PRESS)
			PushEvent(w->id, UI_EVENT_MOUSE_DOWN, button, w->context->GetHoverElement());

		RmlGLFW::ProcessMouseButtonCallback(w->context, button, action, mods);
	});

	glfwSetScrollCallback(glfw, [](GLFWwindow* gw, double, double yoffset) {
		UiWindow* w = FromGlfw(gw);

		w->needs_render = true;
		PushEvent(w->id, UI_EVENT_WHEEL, yoffset > 0 ? 1 : -1, w->context->GetHoverElement());
		RmlGLFW::ProcessScrollCallback(w->context, yoffset, w->modifiers);
	});

	glfwSetFramebufferSizeCallback(glfw, [](GLFWwindow* gw, int, int) {
		FromGlfw(gw)->dims_dirty = true;
		FromGlfw(gw)->needs_render = true;
	});

	glfwSetWindowContentScaleCallback(glfw, [](GLFWwindow* gw, float, float) {
		FromGlfw(gw)->dims_dirty = true;
		FromGlfw(gw)->needs_render = true;
	});

	//the system asks to redraw
	glfwSetWindowRefreshCallback(glfw, [](GLFWwindow* gw) { FromGlfw(gw)->needs_render = true; });
	glfwSetWindowFocusCallback(glfw, [](GLFWwindow* gw, int) { FromGlfw(gw)->needs_render = true; });

	glfwSetWindowCloseCallback(glfw, [](GLFWwindow* gw) {
		glfwSetWindowShouldClose(gw, GLFW_FALSE);
		PushEvent(FromGlfw(gw)->id, UI_EVENT_CLOSE, 0, nullptr);
	});
}

static void UpdateDragAndResize(UiWindow* w)
{
	if (w->dragging)
	{
		if (glfwGetMouseButton(w->glfw, GLFW_MOUSE_BUTTON_LEFT) != GLFW_PRESS)
			w->dragging = false;
		else
		{
			double x, y;
			int window_x, window_y;

			glfwGetCursorPos(w->glfw, &x, &y);
			glfwGetWindowPos(w->glfw, &window_x, &window_y);
			glfwSetWindowPos(w->glfw, window_x + int(x - w->drag_x), window_y + int(y - w->drag_y));
		}
	}

	if (w->resize_edges)
	{
		if (glfwGetMouseButton(w->glfw, GLFW_MOUSE_BUTTON_LEFT) != GLFW_PRESS)
		{
			w->resize_edges = 0;

			return;
		}

		double x, y;
		int window_x, window_y;

		glfwGetCursorPos(w->glfw, &x, &y);
		glfwGetWindowPos(w->glfw, &window_x, &window_y);

		const int delta_x = int(window_x + x - w->resize_cursor_x), delta_y = int(window_y + y - w->resize_cursor_y);
		int new_x = w->resize_x, new_y = w->resize_y, new_width = w->resize_width, new_height = w->resize_height;

		if (w->resize_edges & EDGE_RIGHT)
			new_width = std::max(MIN_WIDTH, w->resize_width + delta_x);

		if (w->resize_edges & EDGE_BOTTOM)
			new_height = std::max(w->min_height, w->resize_height + delta_y);

		if (w->resize_edges & EDGE_LEFT)
		{
			new_width = std::max(MIN_WIDTH, w->resize_width - delta_x);
			new_x = w->resize_x + w->resize_width - new_width;
		}

		if (w->resize_edges & EDGE_TOP)
		{
			new_height = std::max(w->min_height, w->resize_height - delta_y);
			new_y = w->resize_y + w->resize_height - new_height;
		}

		glfwSetWindowPos(w->glfw, new_x, new_y);
		glfwSetWindowSize(w->glfw, new_width, new_height);
	}
}

static bool IsMinimized(UiWindow* w)
{
	int framebuffer_width = 0, framebuffer_height = 0;

	glfwGetFramebufferSize(w->glfw, &framebuffer_width, &framebuffer_height);

	return glfwGetWindowAttrib(w->glfw, GLFW_ICONIFIED) || framebuffer_width <= 0 || framebuffer_height <= 0;
}

static void UpdateMinHeight(UiWindow* w)
{
	if (!w->resizable)
		return;

	Rml::ElementList elements;

	w->document->QuerySelectorAll(elements, "[data-keep-visible]");

	float overflow = -std::numeric_limits<float>::infinity();

	for (Rml::Element* element : elements)
	{
		const float top = element->GetAbsoluteOffset(Rml::BoxArea::Content).y;
		const float bottom = top + element->GetBox().GetSize(Rml::BoxArea::Content).y;

		float children_bottom = top;

		for (int i = 0; i < element->GetNumChildren(); i++)
		{
			Rml::Element* child = element->GetChild(i);

			if (!child->IsVisible())
				continue;

			const Rml::Box& box = child->GetBox();

			const float child_bottom = child->GetAbsoluteOffset(Rml::BoxArea::Border).y + box.GetSize(Rml::BoxArea::Border).y +
				box.GetEdge(Rml::BoxArea::Margin, Rml::BoxEdge::Bottom);

			children_bottom = std::max(children_bottom, child_bottom);
		}

		overflow = std::max(overflow, children_bottom - bottom);
	}

	if (elements.empty())
		overflow = 0;

	int width, height, framebuffer_width, framebuffer_height;

	glfwGetWindowSize(w->glfw, &width, &height);
	glfwGetFramebufferSize(w->glfw, &framebuffer_width, &framebuffer_height);

	if (framebuffer_height <= 0)
		return;

	const float pixels_to_window = float(height) / float(framebuffer_height);
	const int min_height = std::max(MIN_HEIGHT, height + int(std::ceil(overflow * pixels_to_window)));

	if (min_height == w->min_height)
		return;

	w->min_height = min_height;
	glfwSetWindowSizeLimits(w->glfw, MIN_WIDTH, min_height, GLFW_DONT_CARE, GLFW_DONT_CARE);

	//something something admin warning or update noti
	if (height < min_height)
		glfwSetWindowSize(w->glfw, width, min_height);
}

static bool RenderWindow(UiWindow* w)
{
	//a minimised window has a 0x0 framebuffer.. so dont render anythinh
	if (IsMinimized(w))
	{
		w->dims_dirty = true;

		return false;
	}

	glfwMakeContextCurrent(w->glfw);

	if (w->dims_dirty)
	{
		w->dims_dirty = false;

		int framebuffer_width = 0, framebuffer_height = 0;
		float scale = 1.f;

		glfwGetFramebufferSize(w->glfw, &framebuffer_width, &framebuffer_height);
		glfwGetWindowContentScale(w->glfw, &scale, nullptr);
		w->renderer->SetViewport(framebuffer_width, framebuffer_height);
		w->context->SetDimensions({framebuffer_width, framebuffer_height});
		w->context->SetDensityIndependentPixelRatio(scale);
	}

	w->context->Update();
	UpdateMinHeight(w);
	glClearColor(0, 0, 0, 0);
	glClear(GL_COLOR_BUFFER_BIT);
	w->renderer->BeginFrame();
	w->context->Render();
	w->renderer->EndFrame();
	w->render_due = glfwGetTime() + w->context->GetNextUpdateDelay();

	return true;
}

static void DestroyWindow(UiWindow* w)
{
	glfwMakeContextCurrent(w->glfw);
	Rml::RemoveContext(w->context->GetName());
	Rml::ReleaseRenderManagers();
	w->renderer.reset();
	glfwDestroyWindow(w->glfw);

	if (g_cursor_window == w->glfw)
		g_cursor_window = nullptr;
}

extern "C" int ui_init(const ui_host* host)
{
	g_host = *host;

#if defined(__linux__)
	const char* force_x11 = getenv("IO_WS_X11");

	if (force_x11 && *force_x11 && strcmp(force_x11, "0") != 0)
		glfwInitHint(GLFW_PLATFORM, GLFW_PLATFORM_X11);

	glfwInitHint(GLFW_WAYLAND_LIBDECOR, GLFW_WAYLAND_DISABLE_LIBDECOR);

#endif
	if (!glfwInit())
		return 0;

	g_wayland = glfwGetPlatform() == GLFW_PLATFORM_WAYLAND;
	Rml::SetSystemInterface(&g_system_interface);
	Rml::SetFileInterface(&g_file_interface);

	return Rml::Initialise() ? 1 : 0;
}

extern "C" void ui_shutdown(void)
{
	for (auto& w : g_windows)
		DestroyWindow(w.get());

	g_windows.clear();
	Rml::Shutdown();

	if (g_gl_loaded)
		RmlGL3::Shutdown();

	//gl pointers are getting wiped so next time get them agne
	g_gl_loaded = false;

	for (auto& [shape, cursor] : g_cursors)
		if (cursor)
			glfwDestroyCursor(cursor);

	g_cursors.clear();
	g_cursor_window = nullptr;
	glfwTerminate();
}

extern "C" int ui_load_font(const char* path, const char* family, int weight, int fallback)
{
	return Rml::LoadFontFace(path, family, Rml::Style::FontStyle::Normal, static_cast<Rml::Style::FontWeight>(weight), fallback != 0) ? 1 : 0;
}

extern "C" int ui_open_window(const char* title, int width, int height, int resizable, const char* document, const uint8_t* icon_rgba,
	int icon_width, int icon_height)
{
	glfwDefaultWindowHints();
	glfwWindowHint(GLFW_CONTEXT_VERSION_MAJOR, 3);
	glfwWindowHint(GLFW_CONTEXT_VERSION_MINOR, 3);
	glfwWindowHint(GLFW_OPENGL_PROFILE, GLFW_OPENGL_CORE_PROFILE);
	glfwWindowHint(GLFW_OPENGL_FORWARD_COMPAT, GL_TRUE);
	glfwWindowHint(GLFW_DOUBLEBUFFER, GLFW_TRUE);
	glfwWindowHint(GLFW_DEPTH_BITS, 0);
	glfwWindowHint(GLFW_STENCIL_BITS, 0);
	glfwWindowHint(GLFW_RESIZABLE, g_wayland && resizable ? GLFW_TRUE : GLFW_FALSE);
	glfwWindowHint(GLFW_DECORATED, GLFW_FALSE);
	glfwWindowHint(GLFW_TRANSPARENT_FRAMEBUFFER, GLFW_TRUE);
	glfwWindowHint(GLFW_SCALE_TO_MONITOR, GLFW_TRUE);
	glfwWindowHint(GLFW_VISIBLE, GLFW_FALSE);
	glfwWindowHintString(GLFW_X11_CLASS_NAME, "input-overlay-ws");
	glfwWindowHintString(GLFW_X11_INSTANCE_NAME, "input-overlay-ws");
	glfwWindowHintString(GLFW_WAYLAND_APP_ID, "input-overlay-ws");

	GLFWwindow* glfw = glfwCreateWindow(width, height, title, nullptr, nullptr);

	if (!glfw)
		return 0;

	glfwMakeContextCurrent(glfw);

	//no vsync
	glfwSwapInterval(0);

	if (!g_gl_loaded)
	{
		Rml::String message;

		if (!RmlGL3::Initialize(&message))
		{
			glfwDestroyWindow(glfw);

			return 0;
		}

		g_gl_loaded = true;
	}

	auto w = std::make_unique<UiWindow>();

	w->id = g_next_window_id++;
	w->glfw = glfw;
	w->resizable = resizable != 0;
	w->renderer = std::make_unique<UiRenderer>();

	if (!*w->renderer)
	{
		glfwDestroyWindow(glfw);

		return 0;
	}

	w->listener.window = w.get();
	glfwSetWindowUserPointer(glfw, w.get());

	int framebuffer_width = 0, framebuffer_height = 0;

	glfwGetFramebufferSize(glfw, &framebuffer_width, &framebuffer_height);
	w->renderer->SetViewport(framebuffer_width, framebuffer_height);
	w->context = Rml::CreateContext("window" + Rml::ToString(w->id), {framebuffer_width, framebuffer_height}, w->renderer.get());

	if (!w->context)
	{
		glfwDestroyWindow(glfw);

		return 0;
	}

	w->document = w->context->LoadDocument(document);

	if (!w->document)
	{
		Rml::RemoveContext(w->context->GetName());
		glfwDestroyWindow(glfw);

		return 0;
	}

	w->document->AddEventListener(Rml::EventId::Click, &w->listener);
	w->document->AddEventListener(Rml::EventId::Change, &w->listener);
	w->document->AddEventListener(Rml::EventId::Mousedown, &w->listener);
	w->document->AddEventListener(Rml::EventId::Blur, &w->listener, true);
	w->document->Show();

	//wl gets the icon from the desktop file
	if (!g_wayland && icon_rgba && icon_width > 0 && icon_height > 0)
	{
		GLFWimage image = {icon_width, icon_height, const_cast<unsigned char*>(icon_rgba)};

		glfwSetWindowIcon(glfw, 1, &image);
	}

	GLFWmonitor* monitor = g_wayland ? nullptr : glfwGetPrimaryMonitor();

	if (monitor)
	{
		int monitor_x, monitor_y, monitor_width, monitor_height, window_width, window_height;

		glfwGetMonitorWorkarea(monitor, &monitor_x, &monitor_y, &monitor_width, &monitor_height);
		glfwGetWindowSize(glfw, &window_width, &window_height);
		glfwSetWindowPos(glfw, monitor_x + (monitor_width - window_width) / 2, monitor_y + (monitor_height - window_height) / 2);
	}

	glfwSetInputMode(glfw, GLFW_LOCK_KEY_MODS, GLFW_TRUE);
	SetupCallbacks(glfw);

	UiWindow* raw = w.get();

	g_windows.push_back(std::move(w));

	if (RenderWindow(raw))
		glfwSwapBuffers(glfw);

	glfwShowWindow(glfw);
	glfwFocusWindow(glfw);

	return raw->id;
}

extern "C" void ui_close_window(int window)
{
	for (auto it = g_windows.begin(); it != g_windows.end(); ++it)
	{
		if ((*it)->id == window)
		{
			DestroyWindow(it->get());
			g_windows.erase(it);

			return;
		}
	}
}

extern "C" int ui_window_exists(int window)
{
	return FindWindow(window) ? 1 : 0;
}

extern "C" void ui_minimize_window(int window)
{
	if (UiWindow* w = FindWindow(window))
		glfwIconifyWindow(w->glfw);
}

extern "C" void ui_focus_window(int window)
{
	if (UiWindow* w = FindWindow(window))
	{
		glfwRestoreWindow(w->glfw);
		glfwShowWindow(w->glfw);
		glfwFocusWindow(w->glfw);
	}
}

static Rml::Element* ById(int window, const char* id)
{
	UiWindow* w = FindWindow(window);

	if (!w || !w->document)
		return nullptr;

	w->needs_render = true;

	return w->document->GetElementById(id);
}

extern "C" void ui_set_inner_rml(int window, const char* id, const char* rml)
{
	if (Rml::Element* e = ById(window, id))
		e->SetInnerRML(rml);
}

extern "C" void ui_set_attribute(int window, const char* id, const char* name, const char* value)
{
	if (Rml::Element* e = ById(window, id))
		e->SetAttribute(name, Rml::String(value));
}

extern "C" void ui_remove_attribute(int window, const char* id, const char* name)
{
	if (Rml::Element* e = ById(window, id))
		e->RemoveAttribute(name);
}

extern "C" int ui_has_attribute(int window, const char* id, const char* name)
{
	Rml::Element* e = ById(window, id);

	return e && e->HasAttribute(name) ? 1 : 0;
}

extern "C" void ui_set_class(int window, const char* id, const char* class_name, int active)
{
	if (Rml::Element* e = ById(window, id))
		e->SetClass(class_name, active != 0);
}

extern "C" void ui_set_property(int window, const char* id, const char* name, const char* value)
{
	if (Rml::Element* e = ById(window, id))
		e->SetProperty(name, value);
}

extern "C" void ui_remove_property(int window, const char* id, const char* name)
{
	if (Rml::Element* e = ById(window, id))
		e->RemoveProperty(name);
}

extern "C" size_t ui_get_value(int window, const char* id, char* out, size_t cap)
{
	auto* control = rmlui_dynamic_cast<Rml::ElementFormControl*>(ById(window, id));

	if (!control || cap == 0)
		return 0;

	Rml::String value = control->GetValue();
	size_t length = std::min(value.size(), cap - 1);

	memcpy(out, value.data(), length);
	out[length] = 0;

	return value.size();
}

extern "C" void ui_set_value(int window, const char* id, const char* value)
{
	if (auto* control = rmlui_dynamic_cast<Rml::ElementFormControl*>(ById(window, id)))
		control->SetValue(value);
}

extern "C" void ui_select_clear(int window, const char* id)
{
	if (auto* select = rmlui_dynamic_cast<Rml::ElementFormControlSelect*>(ById(window, id)))
		select->RemoveAll();
}

extern "C" void ui_select_add(int window, const char* id, const char* label, const char* value, int selectable, const char* class_name)
{
	if (auto* select = rmlui_dynamic_cast<Rml::ElementFormControlSelect*>(ById(window, id)))
	{
		const int index = select->Add(label, value, -1, selectable != 0);

		if (class_name && *class_name)
			if (Rml::Element* option = select->GetOption(index))
				option->SetClassNames(class_name);
	}
}

extern "C" void ui_blur(int window)
{
	UiWindow* w = FindWindow(window);

	if (!w)
		return;

	w->needs_render = true;

	if (Rml::Element* focus = w->context->GetFocusElement())
		focus->Blur();
}

extern "C" int ui_poll_event(ui_event* out)
{
	if (g_events.empty())
		return 0;

	*out = g_events.front();
	g_events.pop_front();

	return 1;
}

extern "C" void ui_frame(double max_wait)
{
	double now = glfwGetTime();
	double wait = max_wait;

	for (auto& w : g_windows)
	{
		if (IsMinimized(w.get()))
			continue;

		const bool pending = w->needs_render || w->dragging || w->resize_edges;
		const double next_render = pending ? now : w->render_due;
		const double earliest = w->last_render + MIN_FRAME_TIME;

		wait = std::min(wait, std::max(next_render, earliest) - now);
	}

	if (wait > 0.0)
		glfwWaitEventsTimeout(wait);
	else
		glfwPollEvents();

	now = glfwGetTime();

	for (auto& w : g_windows)
	{
		UpdateDragAndResize(w.get());

		const bool due = w->needs_render || now >= w->render_due || w->dragging || w->resize_edges;

		if (!due || now - w->last_render < MIN_FRAME_TIME)
			continue;

		w->needs_render = false;
		w->last_render = now;

		if (RenderWindow(w.get()))
			glfwSwapBuffers(w->glfw);
	}
}

extern "C" void ui_wake(void)
{
	glfwPostEmptyEvent();
}

extern "C" void ui_set_clipboard(const char* text)
{
	glfwSetClipboardString(nullptr, text);
}
