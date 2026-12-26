iced_tiny_skia 0.13.0 (MIT, https://github.com/iced-rs/iced) with two fixes for windows drawn without a graphics card:
SVGs were scaled twice on HiDPI screens, and shadows were painted again over the whole dialog with every partial
redraw until it was black. Can go as soon as an iced release contains the fixes.
