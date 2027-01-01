## Regarding new Analog device support

First of all thanks for wanting to contribute!

analog keyboard support comes from [Soup](https://github.com/calamity-inc/Soup) (`soup/AnalogueKeyboard.cpp`), the library behind [AnalogSense](https://github.com/AnalogSense). so if you'd like to add or request a new device, please do so over on Soup instead of this repo. the web configurator analog preview uses AnalogSense [JavaScript SDK](https://github.com/AnalogSense/JavaScript-SDK)

This benefits all projects that use it rather than isolating the newly added device to this repo only :p

once soup supports it, the device also needs an entry in `common/src/services/analog/catalog.rs` here (and its vendor id in the udev rule in `web/docs/pages/installing/linux-permissions.md`)
