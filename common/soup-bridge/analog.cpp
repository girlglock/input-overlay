//for soup AnalogueKeyboard https://github.com/calamity-inc/Soup
#include <cstddef>
#include <cstdint>
#include <exception>
#include <vector>

#include <soup/AnalogueKeyboard.hpp>

struct io_analog_list
{
	std::vector<soup::AnalogueKeyboard> keyboards;
};

struct io_analog_info
{
	const char* name;
	uint16_t vendor_id;
	uint16_t product_id;
	int have_permission;
	int is_poll;
};

using io_analog_keyboard = soup::AnalogueKeyboard;

extern "C"
{
	io_analog_list* io_analog_list_all()
	{
		try
		{
			return new io_analog_list{soup::AnalogueKeyboard::getAll(true)};
		}
		catch (const std::exception&)
		{
			return nullptr;
		}
	}

	size_t io_analog_list_len(const io_analog_list* list)
	{
		return list ? list->keyboards.size() : 0;
	}

	//moves a keyboard out of the list... its freed with io_analog_free
	io_analog_keyboard* io_analog_list_take(io_analog_list* list, size_t index)
	{
		if (!list || index >= list->keyboards.size())
			return nullptr;

		try
		{
			return new soup::AnalogueKeyboard(std::move(list->keyboards[index]));
		}
		catch (const std::exception&)
		{
			return nullptr;
		}
	}

	void io_analog_list_free(io_analog_list* list)
	{
		delete list;
	}

	io_analog_info io_analog_get_info(const io_analog_keyboard* keyboard)
	{
		return {
			keyboard->name.c_str(),
			keyboard->hid.vendor_id,
			keyboard->hid.product_id,
			keyboard->havePermission() ? 1 : 0,
			keyboard->isPoll() ? 1 : 0,
		};
	}

	int io_analog_disconnected(const io_analog_keyboard* keyboard)
	{
		return keyboard->disconnected ? 1 : 0;
	}

	//the pressed keys as hid scancodes and depths 0to1
	size_t io_analog_read(io_analog_keyboard* keyboard, uint8_t* scancodes, float* depths, size_t capacity)
	{
		try
		{
			const auto keys = keyboard->getActiveKeys();
			size_t count = 0;

			for (const auto& key : keys)
			{
				if (count == capacity)
					break;

				scancodes[count] = key.getHidScancode();
				depths[count] = key.getFValue();
				count++;
			}

			return count;
		}
		catch (const std::exception&)
		{
			keyboard->disconnected = true;

			return 0;
		}
	}

	//wakes up a blocked io_analog_read from another thread
	void io_analog_cancel(io_analog_keyboard* keyboard)
	{
		keyboard->hid.cancelReceiveReport();
	}

	void io_analog_free(io_analog_keyboard* keyboard)
	{
		delete keyboard;
	}
}
