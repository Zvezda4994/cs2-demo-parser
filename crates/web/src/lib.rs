//! What the web page can call. `web/worker.js` is the other side.
//!
//! WebAssembly functions can only take and return numbers, so bytes go through two
//! buffers that JavaScript can see in the memory of the module:
//!
//! 1. `input(size)` makes the input buffer that large and returns where it is.
//!    JavaScript copies the next piece of the file there and calls `push(size)`.
//! 2. After the last piece, `finish()` builds the match.
//! 3. `finish`, `report`, `data` and `ticks` leave text in the output buffer, which
//!    is at `output()` and has `output_size()` bytes.
//!
//! About unsafe: `#[no_mangle]` counts as unsafe, because two functions with the same
//! name in one program would be undefined behavior. I need it, or JavaScript can't
//! find the functions, and it is the only thing that is allowed here. There is no
//! unsafe block: JavaScript writes into the buffers, Rust never follows a pointer.

mod app;

use app::App;
use std::cell::RefCell;

thread_local! {
    // A module in a worker has one thread, so this is just a global variable.
    static APP: RefCell<App> = RefCell::default();
}

fn app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with_borrow_mut(f)
}

/// Makes room for the next piece and returns its address.
#[allow(unsafe_code)] // Exported name, see above.
#[no_mangle]
pub extern "C" fn input(size: usize) -> *mut u8 {
    app(|a| a.input(size).as_mut_ptr())
}

/// Parses the piece in the input buffer. Returns 0 if there is no point in sending
/// more of the file.
#[allow(unsafe_code)] // Exported name, see above.
#[no_mangle]
pub extern "C" fn push(size: usize) -> u32 {
    app(|a| a.push(size)).into()
}

/// Ends the parsing. Returns 1 and gives the list of players as JSON, or returns 0
/// and gives an error message.
#[allow(unsafe_code)] // Exported name, see above.
#[no_mangle]
pub extern "C" fn finish() -> u32 {
    app(App::finish).into()
}

/// The review of a player as HTML. Returns 0 if there is no such player.
#[allow(unsafe_code)] // Exported name, see above.
#[no_mangle]
pub extern "C" fn report(player: usize) -> u32 {
    app(|a| a.report(player)).into()
}

/// The same data that the command line tool prints, as JSON. Returns 0 if there is
/// no such player.
#[allow(unsafe_code)] // Exported name, see above.
#[no_mangle]
pub extern "C" fn data(player: usize) -> u32 {
    app(|a| a.data(player)).into()
}

/// The tick records of a player as CSV. Returns 0 if there is no such player.
#[allow(unsafe_code)] // Exported name, see above.
#[no_mangle]
pub extern "C" fn ticks(player: usize, every: i32) -> u32 {
    app(|a| a.ticks(player, every)).into()
}

#[allow(unsafe_code)] // Exported name, see above.
#[no_mangle]
pub extern "C" fn output() -> *const u8 {
    app(|a| a.output.as_ptr())
}

#[allow(unsafe_code)] // Exported name, see above.
#[no_mangle]
pub extern "C" fn output_size() -> usize {
    app(|a| a.output.len())
}
