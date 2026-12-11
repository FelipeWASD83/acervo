//! The shared command functions are plain Rust calls in the native build: `#[tauri::command]` leaves them as they are.

use proc_macro::TokenStream;

#[proc_macro_attribute]
pub fn command(_attr: TokenStream, item: TokenStream) -> TokenStream {
    item
}
