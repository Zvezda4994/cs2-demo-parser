//! Turns a match into text: HTML, JSON and CSV. The command line tool and the web
//! page both use this, so they can only differ if the compiled code does.
//! Nothing in here touches files.

pub mod data;
pub mod report;
mod rounds;
