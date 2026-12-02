# Engine folders hold real files under their SONAME, no symlinks

- Date: 2026-11-05
- Status: accepted

## Decision

When copying a llama.cpp release into `bin/<platform>/engine-<backend>/` (or the macOS bundle), keep `llama-server`, `llama-bench`, their two `*-impl` libraries, every other shared library under its SONAME (`libllama.so.0`, `libggml.0.dylib`) as a real file, unversioned backend plugins (`libggml-cpu-haswell.so`, `ggml-vulkan.dll`), and the license files. Drop the unversioned and fully versioned symlink names, every other tool (`llama-cli`, `llama-connect`, and so on), and their `*-impl` libraries. `scripts/fetch-engine.sh` applies this rule.

## Why

exFAT has no symlinks, and the macOS and Linux archives use `libfoo -> libfoo.0 -> libfoo.0.29.0` chains. The binaries load the SONAME through `@rpath`/`@loader_path` (macOS) or `RUNPATH=$ORIGIN` (Linux), so the SONAME copy is enough. Copying every name would triple the library size. `llama-connect` opens a peer-to-peer tunnel and has no place on the stick. The macOS result (30 MB) matched a hand-built dependency closure from `otool -L` file for file.
