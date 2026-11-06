# Server reaches the library through a `LibraryBackend` trait

- Date: 2026-11-05
- Status: accepted

## Decision

`prepstick-server` calls the library through its own `LibraryBackend` and `AnswerTools` traits (`crates/server/src/library_backend.rs`). `RealLibrary` forwards each method to `prepstick_library`. `start_with(config, ServerOptions { library, .. })` lets callers pass another backend; `start` opens the real library. Every library call runs on `spawn_blocking`, so a panic inside the library turns into a request error and chat keeps working.

## Why

The library was being written in parallel and its bodies were `todo!()`. A trait let the server's chat pipeline, tool loop, and citation handling be tested end to end with a fake library and a mock engine. Calling `prepstick_library` directly from the handlers would have blocked those tests until the library landed.

## Follow-up

Add a server test that uses a real `Library` fixture once the library crate exposes a way to build one.
