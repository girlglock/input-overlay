//built into glfw target
#include "internal.h"

#if defined(_GLFW_WAYLAND)

#include "wayland-client-protocol.h"
#include "xdg-shell-client-protocol.h"

void io_wayland_start_move(GLFWwindow* handle)
{
	_GLFWwindow* window = (_GLFWwindow*) handle;

	if (window->wl.xdg.toplevel)
		xdg_toplevel_move(window->wl.xdg.toplevel, _glfw.wl.seat, _glfw.wl.serial);
}

//edge is xdg_toplevel_resize_edge bits
void io_wayland_start_resize(GLFWwindow* handle, int edges)
{
	_GLFWwindow* window = (_GLFWwindow*) handle;

	if (window->wl.xdg.toplevel)
		xdg_toplevel_resize(window->wl.xdg.toplevel, _glfw.wl.seat, _glfw.wl.serial, edges);
}

#endif
