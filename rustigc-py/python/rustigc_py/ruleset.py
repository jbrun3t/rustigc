# SPDX-License-Identifier: GPL-2.0-or-later WITH Classpath-exception-2.0

"""Rules that score a track."""

from __future__ import annotations

import rustigc_py._bindings as rib


class Ruleset:
    """Set of rules to score against.

    A ruleset is a preset, or JSON content from the caller in the format of the presets.
    """

    def __init__(self, ruleset: rib.RustRuleset):
        """Wrap a raw ruleset. Use `preset` or `from_json` to create one."""
        self._ruleset = ruleset

    @classmethod
    def preset(cls, id: str) -> Ruleset:
        """Return the preset `id`, one of `preset_names()`.

        Raises:
            ValueError: `id` is not one of `preset_names()`.
        """
        return cls(rib.RustRuleset.preset(id))

    @classmethod
    def from_json(cls, text: str) -> Ruleset:
        """Return a ruleset from JSON content in the format of the presets.

        Raises:
            ValueError: `text` is not a usable ruleset. The message gives the line and the column.
        """
        return cls(rib.RustRuleset.from_json(text))

    @property
    def name(self) -> str:
        """Name that each result of this ruleset reports."""
        return self._ruleset.name

    def __repr__(self) -> str:
        return repr(self._ruleset)
