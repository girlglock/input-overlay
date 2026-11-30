//soup-bridge/analog.cpp
use std::ffi::{c_char, CStr};
use std::ptr::NonNull;

#[repr(C)]
struct List {
    _private: [u8; 0],
}

#[repr(C)]
struct RawKeyboard {
    _private: [u8; 0],
}

#[repr(C)]
struct Info {
    name: *const c_char,
    vendor_id: u16,
    product_id: u16,
    have_permission: i32,
    is_poll: i32,
}

extern "C" {
    fn io_analog_list_all() -> *mut List;
    fn io_analog_list_len(list: *const List) -> usize;
    fn io_analog_list_take(list: *mut List, index: usize) -> *mut RawKeyboard;
    fn io_analog_list_free(list: *mut List);
    fn io_analog_get_info(keyboard: *const RawKeyboard) -> Info;
    fn io_analog_disconnected(keyboard: *const RawKeyboard) -> i32;
    
    fn io_analog_read(
        keyboard: *mut RawKeyboard,
        scancodes: *mut u8,
        depths: *mut f32,
        capacity: usize,
    ) -> usize;
    
    fn io_analog_cancel(keyboard: *mut RawKeyboard);
    fn io_analog_free(keyboard: *mut RawKeyboard);
}

pub struct Keyboard {
    raw: NonNull<RawKeyboard>,
    pub name: String,
    pub ids: (u16, u16),
    pub have_permission: bool,
    pub is_poll: bool,
}

//owning device thread reads, others cancel
unsafe impl Send for Keyboard {}
unsafe impl Sync for Keyboard {}

impl Keyboard {
    pub fn all() -> Vec<Keyboard> {
        unsafe {
            let list = io_analog_list_all();

            if list.is_null() {
                return Vec::new();
            }

            let keyboards = (0..io_analog_list_len(list))
                .filter_map(|index| NonNull::new(io_analog_list_take(list, index)))
                .map(|raw| Keyboard::new(raw))
                .collect();

            io_analog_list_free(list);

            keyboards
        }
    }

    unsafe fn new(raw: NonNull<RawKeyboard>) -> Keyboard {
        let info = io_analog_get_info(raw.as_ptr());

        Keyboard {
            raw,
            name: CStr::from_ptr(info.name).to_string_lossy().into_owned(),
            ids: (info.vendor_id, info.product_id),
            have_permission: info.have_permission != 0,
            is_poll: info.is_poll != 0,
        }
    }

    pub fn disconnected(&self) -> bool {
        unsafe { io_analog_disconnected(self.raw.as_ptr()) != 0 }
    }

    //hid scancode, depth
    //blocks until report.. unless polled
    pub fn read(&self, scancodes: &mut [u8], depths: &mut [f32]) -> usize {
        let capacity = scancodes.len().min(depths.len());

        unsafe {
            io_analog_read(
                self.raw.as_ptr(),
                scancodes.as_mut_ptr(),
                depths.as_mut_ptr(),
                capacity,
            )
        }
    }

    pub fn cancel(&self) {
        unsafe { io_analog_cancel(self.raw.as_ptr()) }
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        unsafe { io_analog_free(self.raw.as_ptr()) }
    }
}
