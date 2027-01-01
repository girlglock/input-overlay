# linux: needed perms and rules

these steps let input-overlay read your keyboard and mouse. do this before using either setup method below.

instead of adding yourself to the `input` group (which gives access to **every** input device: gamepads, touchscreens, power buttons, etc), you make a dedicated `input-overlay` group and give it access to only your keyboards and mice.

1. create the group and add yourself to it

   ```bash
   sudo groupadd --system input-overlay
   sudo usermod -aG input-overlay $USER
   ```

2. give the group read-only access to keyboards and mice

   ```bash
   printf '%s\n' \
     'SUBSYSTEM=="input", KERNEL=="event*", ENV{ID_INPUT_KEYBOARD}=="1", GROUP="input-overlay", MODE="0640"' \
     'SUBSYSTEM=="input", KERNEL=="event*", ENV{ID_INPUT_MOUSE}=="1", GROUP="input-overlay", MODE="0640"' \
     | sudo tee /etc/udev/rules.d/99-input-overlay.rules
   ```

3. set up analog support *(optional)*

   this only has supported brands. these need read **and** write (`0660`),
   
   because on some brands it needs to shout at the keyboard "hey start telling me the analog values"

   ```bash
   printf '%s\n' \
     'SUBSYSTEM=="hidraw", ATTRS{idVendor}=="31e3", GROUP="input-overlay", MODE="0660"' \
     'SUBSYSTEM=="hidraw", ATTRS{idVendor}=="03eb", GROUP="input-overlay", MODE="0660"' \
     'SUBSYSTEM=="hidraw", ATTRS{idVendor}=="1532", GROUP="input-overlay", MODE="0660"' \
     'SUBSYSTEM=="hidraw", ATTRS{idVendor}=="19f5", GROUP="input-overlay", MODE="0660"' \
     'SUBSYSTEM=="hidraw", ATTRS{idVendor}=="352d", GROUP="input-overlay", MODE="0660"' \
     'SUBSYSTEM=="hidraw", ATTRS{idVendor}=="3434", GROUP="input-overlay", MODE="0660"' \
     'SUBSYSTEM=="hidraw", ATTRS{idVendor}=="362d", GROUP="input-overlay", MODE="0660"' \
     'SUBSYSTEM=="hidraw", ATTRS{idVendor}=="373b", GROUP="input-overlay", MODE="0660"' \
     | sudo tee /etc/udev/rules.d/99-input-overlay-analog.rules
   ```

4. reboot

5. check if worked: `ls -l /dev/input/event*` should show `input-overlay` as the group on your keyboard and mouse's

<details>
<summary>coming from an older version?</summary>

older setup steps added you to the `input` group and used a broader analog rule. you can undo those:

```bash
sudo gpasswd -d $USER input
sudo rm /etc/udev/rules.d/99-analog.rules
```

</details>

<details>
<summary>how to only allow specific devices?</summary>

to limit it to specific devices, match on their ids instead. find the ids with `udevadm info /dev/input/by-id/your_device_id` (look for `ID_VENDOR_ID` and `ID_MODEL_ID`) then use rules like this in `/etc/udev/rules.d/99-input-overlay.rules`:

```
SUBSYSTEM=="input", KERNEL=="event*", ATTRS{idVendor}=="xxxx", ATTRS{idProduct}=="xxxx", GROUP="input-overlay", MODE="0640"
```

`udevadm verify` is usefull to verify the rules file, and to debug a rule you can use `udevadm test /dev/input/eventX`... `evtest` helps to find out which event device actually reacts etc

</details>

next: [installing the standalone app](#installing/standalone) · [installing the obs plugin](#installing/obs-plugin)
