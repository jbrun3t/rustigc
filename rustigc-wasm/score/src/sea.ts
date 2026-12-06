// SPDX-License-Identifier: GPL-2.0-or-later
//
// Entry for the single-executable build, where the wasm is an asset of the executable.
//
// The `require` of a single executable gets only built-in modules, so this file must not use the
// file system. `getRawAsset` gives the bundled bytes without a copy.

import { getRawAsset } from "node:sea";

import { main } from "./cli.js";

main(getRawAsset("wasm"));
