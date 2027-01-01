# configuring your overlay

everything happens in the [configurator](../), the live preview lets you move and resize your elements around 

## style

- you can pick a **style preset** to start from, then tweak colors, glow, outlines, border radius and fonts in the **style** tab.. they can also be adjusted on a per element basis from the elements list on the right
- the **behaviour** tab has everything that isnt.. well looks.., like the scroll combo and the analog, mouse pad and gamepad options

## layout

- you can pick a **layout preset** in the elements panel on the right... i added a few presets in there that i like using every now and then..
- to start from scratch you can press the `clear` button
- `+ add new element` adds keys, mouse buttons, the mouse pad, gamepad parts or the input history
- drag elements around in the live preview (the **snap grid** slider sets the grid size) and drag n drop them in the element tree to change their order (think potoshop layers but you can also set them to move to the very top when active)
- you can select an element in the tree to change its keys, label and its own style overrides bla bla

## presets

- the `save` buttons next to the style and layout presets store your own presets in your browser, `delete` removes them again
- to move your presets to another browser or pc, use [export presets](../gimmick/export-presets.html) and [import presets](../gimmick/import-presets.html).. i know this is scuffed but its on my TODO to make it bettur

## when youre done

- browser source or on-screen overlay: `⎘ copy url`
- obs plugin or on-screen overlay: `⭳ export config file` in the obs plugin tab
- showing your overlay to others: `share`, its the same link but without your auth token

> keep the `⎘ copy url` link to yourself, it has your auth token in it. nothing gets sent over the internet with it, but if you set a custom token that you also use for other things, whoever has the link can deflate and see it

next: [open the configurator](../)
