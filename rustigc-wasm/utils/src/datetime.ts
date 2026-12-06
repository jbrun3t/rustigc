// SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

/**
 * Local time for a track, from the offset that the `TZN` header of the log declares, or UTC.
 * There is no zone lookup.
 *
 * @module
 */

import type { Log } from "rustigc-wasm";

/** Milliseconds in one hour. `TZN` is in hours. */
const HOUR_MS = 3_600_000;

/**
 * Formatter of a shifted instant as a UTC wall clock. It is created on first use: the first `Intl`
 * formatter loads the ICU data, which adds about 10 ms to the start of node 24. A caller that
 * reads no local time must not pay that cost.
 */
let wallClock: Intl.DateTimeFormat | undefined;

/** Returns the formatter, and creates it on the first call. */
function wallClockFormat(): Intl.DateTimeFormat {
	wallClock ??= new Intl.DateTimeFormat("en-GB", {
		timeZone: "UTC",
		year: "numeric",
		month: "2-digit",
		day: "2-digit",
		hour: "2-digit",
		minute: "2-digit",
		second: "2-digit",
		hourCycle: "h23",
	});

	return wallClock;
}

/** Calendar day and wall clock, for example `2022-08-05` and `10:09:32`. */
export interface WallClock {
	date: string;
	time: string;
}

/** Instant from which the timestamps of a track count, with the offset that the log declares. */
export class LocalTime {
	readonly #origin: number;
	readonly #tzn: number | undefined;

	private constructor(origin: number, tzn: number | undefined) {
		this.#origin = origin;
		this.#tzn = tzn;
	}

	/** Creates the local time of `log`. Returns `undefined` if the log has no date. */
	static of(log: Log): LocalTime | undefined {
		const origin = log.datetime();

		return origin === undefined ? undefined : new LocalTime(Date.parse(origin), log.tzn());
	}

	/** Returns the wall clock at `timestamp`, a `Fix.timestamp` in milliseconds. */
	at(timestamp: number): WallClock {
		const shifted = new Date(this.#origin + timestamp + (this.#tzn ?? 0) * HOUR_MS);
		const part: Record<string, string> = {};

		for (const { type, value } of wallClockFormat().formatToParts(shifted)) {
			part[type] = value;
		}

		return {
			date: `${part.year}-${part.month}-${part.day}`,
			time: `${part.hour}:${part.minute}:${part.second}`,
		};
	}

	/** Name of the offset: `UTC+1`, or `UTC` if the log declares none. */
	get zone(): string {
		return this.#tzn === undefined ? "UTC" : `UTC${this.#tzn >= 0 ? "+" : ""}${this.#tzn}`;
	}
}
