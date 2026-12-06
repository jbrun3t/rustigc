#!/usr/bin/env node
// SPDX-License-Identifier: GPL-2.0-or-later
//
// The installed CLI. It reads the wasm from the directory of the bindings.

import { readFileSync } from "node:fs";

import { main } from "./cli.js";

// Resolve from the package entry: the `exports` of the generated manifest hide its subpaths, and
// the wasm is in the same directory as the entry.
main(readFileSync(new URL("rustigc_wasm_bg.wasm", import.meta.resolve("rustigc-wasm"))));
