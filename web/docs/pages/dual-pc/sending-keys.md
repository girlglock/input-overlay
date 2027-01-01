# dual pc: sending keys to another pc

*(eg. from gaming to streaming pc)*

> this will not work with the obs plugin version of the input-overlay-ws! you will have to use the standalone app version!

1. setup and open the standalone app **on your gaming pc**, see [installing the standalone app](#installing/standalone)
2. right-click the tray icon -> settings
3. navigate to the **WS Server** tab
4. under Local HTTP Server, enable the http server
5. change the host to `0.0.0.0` so it accepts connections from other pcs

   _you can also use the local IPv4 address of your gaming pc instead: run `ipconfig` in cmd and copy it (usually 192.168.0.1 or 192.168.X.X with X being 0-255)_

6. click the `open in browser` button inside the http server settings

   _it opens the hosted configurator on your gaming pc's local address, which also fills that address and the ws port into the configurator for you_

5. double check that the address in the hosted **configurator** is your gaming pc's local IPv4 address
6. click the `⎘ copy url` button to copy your hosted overlay url and add it as a browser source in your OBS running on the streaming pc

## cant connect from another pc?

Windows Firewall might block inbound connections by default. Run this in PowerShell **as Administrator** on your gaming pc to allow the ws server ports:

```powershell
New-NetFirewallRule -DisplayName "input-overlay WS" -Direction Inbound -Protocol TCP -LocalPort 4455 -Action Allow
New-NetFirewallRule -DisplayName "input-overlay HTTP" -Direction Inbound -Protocol TCP -LocalPort 4456 -Action Allow
```

> adjust the port numbers if you changed them from the defaults

next: [installing the standalone app](#installing/standalone) · [configuring your overlay](#using/configuring)
