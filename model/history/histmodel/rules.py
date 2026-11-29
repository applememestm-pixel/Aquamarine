"""Which version of a disputed rule the model runs.

`REV6` is the text of revision 6 as written. Each switch names a rule the
model found wrong; `FIXED` is the proposal for revision 7. Tests that show a
hole run under REV6 and must fail there, and pass under FIXED.
"""
from dataclasses import dataclass, replace


@dataclass(frozen=True)
class Rules:
    # §5.3 (3): evidence from X. rev6 — one X event with hlc ≥ op.hlc + 48 h (op.hlc is set by
    # the requester and can be backdated). fixed — two X events, 48 h apart by X's own clock,
    # both made after X saw op.
    confirm_evidence: str = "rev6"
    # §2.1/§12 N15: a Create whose mid collides with another author's. rev6 — "the first stays",
    # which depends on arrival order. fixed — mid = BLAKE3("aq-mid-v1" ‖ author ‖ nonce)[..16],
    # so a mid is bound to its author and cannot be reused by anyone else.
    mid_binding: bool = False
    # §4.2: Read/Deliver "clipped to the last known Create". rev6 read as "stored clipped";
    # fixed — the raw maximum is stored and clipped only for display.
    read_clip_at_view: bool = False
    # §8.2: full_at. rev6 — local time; age = min(local, server) − full_at. A clock that was
    # BEHIND when full_at was written and is corrected later makes the age too large: early
    # compaction. fixed — full_at = max(local, server), age = min(local, server) − full_at:
    # skew of either clock in either direction can only delay compaction.
    full_at_rule: str = "rev6"
    # §8.4: an event of an older epoch that arrives after the transition. rev6 — "не применяется"
    # (dropped). But the transition is undoable while DeleteConv is not compacted (§5.4); a dropped
    # event is then missing. fixed — kept inert until the DeleteConv is compacted.
    keep_old_epoch: bool = False
    trusted_revocation: bool = False


REV6 = Rules()
FIXED = replace(REV6, confirm_evidence="fixed", mid_binding=True, read_clip_at_view=True,
                full_at_rule="fixed", keep_old_epoch=True)
REV7 = replace(FIXED, trusted_revocation=True)

HOUR = 3600 * 1000
DAY = 24 * HOUR
DRIFT = 5 * 60 * 1000
SUSPECT = DAY
Q_MAX = 1000
Q_AGE = 7 * DAY
COMPACT_AGE = 30 * DAY
PENDING_WAIT = 48 * HOUR
