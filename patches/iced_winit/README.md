iced_winit 0.13.0 (MIT, https://github.com/iced-rs/iced) with one fix in `src/program.rs`, `src/program/recovery.rs`
and `src/program/window_manager.rs`: when the graphics driver calls the surface of a window outdated or lost, it is
configured again or created anew. Upstream only asked for another redraw, so the window froze and the loop kept a
processor busy (seen with NVIDIA on Wayland). Lasting failures are retried after a growing pause and logged at most
every ten seconds. Can go as soon as an iced release contains the fix.
