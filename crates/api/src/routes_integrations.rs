//! Gmail integration handlers live in [`crate::gmail`].
pub use crate::gmail::{
    callback, connect, disconnect, messages, remove_credentials, save_credentials, status as gmail,
};
