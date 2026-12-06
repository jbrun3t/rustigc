// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

/**
 * Decoder for `Log.track_bytes`. It is about 10x faster than `Log.track`: `serde_wasm_bindgen`
 * crosses the boundary once per field, and this decoder crosses it once per track.
 *
 * @module
 */

import type { Fix } from "rustigc-wasm";

/** Bytes per fix, as in `#[repr(C)] Fix`. The README gives the layout. */
export const STRIDE = 32;

/**
 * Decodes a full track into one object per fix, in track order.
 *
 * `bytes` must be a whole number of `STRIDE`-byte fixes, as `Log.track_bytes` returns them.
 */
export function fixes(bytes: Uint8Array): Fix[] {
	const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
	const count = bytes.byteLength / STRIDE;
	const out = new Array<Fix>(count);

	for (let i = 0, at = 0; i < count; i++, at += STRIDE) {
		out[i] = {
			timestamp: dv.getUint32(at, true),
			lat: dv.getFloat64(at + 8, true),
			lon: dv.getFloat64(at + 16, true),
			baro_alt: dv.getInt32(at + 24, true),
			gnss_alt: dv.getInt32(at + 28, true),
		};
	}

	return out;
}
