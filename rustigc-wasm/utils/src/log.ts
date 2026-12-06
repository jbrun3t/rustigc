// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

/**
 * `Log` of the binding, which also accepts text and gives local times.
 *
 * @module
 */

import { Log as Binding } from "rustigc-wasm";

import { LocalTime, type WallClock } from "./datetime.js";

/** Converts a string to bytes, one per character, masked to 7 bits. Valid IGC is ASCII (A6). */
function ascii(source: string | Uint8Array): Uint8Array {
	return typeof source === "string"
		? Uint8Array.from(source, (char) => char.charCodeAt(0) & 0x7f)
		: source;
}

/** Parsed IGC log. */
export class Log extends Binding {
	readonly #local: LocalTime | undefined;

	/** Parses `source`, the content of an IGC file as text or as bytes. */
	constructor(source: string | Uint8Array) {
		super(ascii(source));
		this.#local = LocalTime.of(this);
	}

	/**
	 * Returns the wall clock at `timestamp`, shifted by the `TZN` offset of the log. Returns
	 * `undefined` if the log has no date.
	 */
	datetimeAt(timestamp: number): WallClock | undefined {
		return this.#local?.at(timestamp);
	}

	/** Name of the offset of those times: `UTC+1`, or `UTC` if the log declares no offset. */
	get zone(): string {
		return this.#local?.zone ?? "UTC";
	}
}
