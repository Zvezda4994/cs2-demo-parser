"""Compares my parser with demoparser2 on the same demo.

    python scripts/compare_oracle.py dev1 dev2 dev3

A name is looked up in demos.local.json, anything else is used as a path. The
demos run in parallel. The exit code is 1 if anything is different that is not
explained in KNOWN_DIFFERENCES. No player names or Steam IDs are printed.
"""

import argparse
import json
import math
import os
import subprocess
import sys
from collections import Counter, defaultdict
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BINARY = ROOT / "target" / "release" / ("cs2demo.exe" if sys.platform == "win32" else "cs2demo")

# Events that demoparser2 makes up itself. They are not in the demo's event list,
# so my raw event output can't have them.
MADE_UP_EVENTS = {"round_end", "fire_bullets", "player_bullet_hit", "rank_update", "server_cvar"}

HITGROUPS = {
    0: "generic", 1: "head", 2: "chest", 3: "stomach", 4: "left_arm", 5: "right_arm",
    6: "left_leg", 7: "right_leg", 8: "neck", 9: "unk", 10: "gear",
}

# Event keys that hold a player: my key -> the start of the oracle's column.
PLAYER_KEYS = {"userid": "user", "attacker": "attacker", "assister": "assister", "victim": "victim"}

# My field name -> the oracle's name.
PAWN, CTRL = "CCSPlayerPawn", "CCSPlayerController"
BODY = f"{PAWN}.CBodyComponentBaseAnimGraph"
FIELDS = {
    f"{PAWN}.m_iHealth": None,
    f"{PAWN}.m_ArmorValue": None,
    f"{PAWN}.m_lifeState": None,
    f"{PAWN}.m_iTeamNum": None,
    f"{PAWN}.m_fFlags": None,
    f"{PAWN}.m_szLastPlaceName": None,
    f"{PAWN}.m_flFlashDuration": None,
    f"{PAWN}.m_flFlashMaxAlpha": None,
    f"{PAWN}.m_bIsScoped": None,
    f"{PAWN}.m_bIsWalking": None,
    f"{PAWN}.m_bIsDefusing": None,
    f"{PAWN}.m_bInBuyZone": None,
    f"{PAWN}.m_bInBombZone": None,
    f"{PAWN}.m_bSpotted": None,
    f"{PAWN}.m_iShotsFired": None,
    f"{PAWN}.m_nWhichBombZone": None,
    f"{PAWN}.m_flVelocityModifier": None,
    f"{PAWN}.m_unCurrentEquipmentValue": None,
    f"{PAWN}.m_unRoundStartEquipmentValue": None,
    f"{PAWN}.m_unFreezetimeEndEquipmentValue": None,
    f"{PAWN}.m_hController": None,
    f"{PAWN}.m_angEyeAngles": ("pitch", "yaw"),
    f"{PAWN}.CBodyComponent.m_cellX": f"{BODY}.m_cellX",
    f"{PAWN}.CBodyComponent.m_cellY": f"{BODY}.m_cellY",
    f"{PAWN}.CBodyComponent.m_cellZ": f"{BODY}.m_cellZ",
    f"{PAWN}.CBodyComponent.m_vecX": f"{BODY}.m_vecX",
    f"{PAWN}.CBodyComponent.m_vecY": f"{BODY}.m_vecY",
    f"{PAWN}.CBodyComponent.m_vecZ": f"{BODY}.m_vecZ",
    f"{PAWN}.m_pWeaponServices.m_hActiveWeapon": f"{PAWN}.CCSPlayer_WeaponServices.m_hActiveWeapon",
    f"{PAWN}.m_pItemServices.m_bHasHelmet": f"{PAWN}.CCSPlayer_ItemServices.m_bHasHelmet",
    f"{PAWN}.m_pItemServices.m_bHasDefuser": f"{PAWN}.CCSPlayer_ItemServices.m_bHasDefuser",
    f"{PAWN}.m_pMovementServices.m_flDuckAmount": f"{PAWN}.CCSPlayer_MovementServices.m_flDuckAmount",
    f"{PAWN}.m_pMovementServices.m_flMaxspeed": f"{PAWN}.CCSPlayer_MovementServices.m_flMaxspeed",
    f"{CTRL}.m_iPing": None,
    f"{CTRL}.m_iTeamNum": None,
    f"{CTRL}.m_iScore": None,
    f"{CTRL}.m_iMVPs": None,
    f"{CTRL}.m_bPawnIsAlive": None,
    f"{CTRL}.m_iPawnHealth": None,
    f"{CTRL}.m_pInGameMoneyServices.m_iAccount":
        f"{CTRL}.CCSPlayerController_InGameMoneyServices.m_iAccount",
    f"{CTRL}.m_pInGameMoneyServices.m_iTotalCashSpent":
        f"{CTRL}.CCSPlayerController_InGameMoneyServices.m_iTotalCashSpent",
    f"{CTRL}.m_pInGameMoneyServices.m_iCashSpentThisRound":
        f"{CTRL}.CCSPlayerController_InGameMoneyServices.m_iCashSpentThisRound",
    f"{CTRL}.m_pActionTrackingServices.m_iKills":
        f"{CTRL}.CCSPlayerController_ActionTrackingServices.m_iKills",
    f"{CTRL}.m_pActionTrackingServices.m_iDamage":
        f"{CTRL}.CCSPlayerController_ActionTrackingServices.m_iDamage",
}



def doubled(mine, theirs):
    """demoparser2 returns every round_officially_ended twice. This checks that it
    is exactly that: the same ticks as mine, two of each."""
    return sorted(t["tick"] for t in theirs) == sorted(2 * [m["tick"] for m in mine])


def not_supported(mine, theirs):
    """demoparser2 lists player_connect as an event but returns no rows for it.
    The demo does have them: a player_connect_full follows for the same player."""
    return bool(mine) and not theirs


# Event name -> a check that the difference is exactly the one I looked into. If
# the check fails, the event counts as a mismatch like any other.
KNOWN_DIFFERENCES = {"round_officially_ended": doubled, "player_connect": not_supported}


def ours(demo, *args):
    """Runs my tool and returns one dict per line of output."""
    run = subprocess.run([BINARY, args[0], demo, *args[1:]], capture_output=True, check=False)
    if run.returncode != 0:
        raise RuntimeError(run.stderr.decode())
    return [json.loads(line) for line in run.stdout.splitlines()]


def is_missing(v):
    return v is None or v == "" or (isinstance(v, float) and math.isnan(v))


def same(a, b):
    if a == b:
        return True
    if is_missing(a) or is_missing(b):
        return is_missing(a) and is_missing(b)
    if isinstance(a, str) or isinstance(b, str):
        return str(a) == str(b)
    if isinstance(a, float) or isinstance(b, float):
        return math.isclose(float(a), float(b), rel_tol=1e-5, abs_tol=1e-3)
    return int(a) == int(b)


class Report:
    def __init__(self):
        self.rows = []

    def add(self, check, name, total, bad, example="", known=None):
        self.rows.append((check, name, total, bad, example, known))


def compare_events(parser, demo, report):
    mine = defaultdict(list)
    for event in ours(demo, "events"):
        mine[event["event"]].append(event)
    add_missing_steam_ids(mine)
    names = set(parser.list_game_events()) - MADE_UP_EVENTS
    # One call for all events, because every call reads the whole demo again.
    tables = {n: t.to_dict("records") for n, t in parser.parse_events(sorted(names)) if len(t)}
    for name in sorted(names | set(mine)):
        theirs = tables.get(name, [])
        difference = abs(len(theirs) - len(mine[name]))
        example = f"mine {len(mine[name])}, oracle {len(theirs)}" if difference else ""
        explain = KNOWN_DIFFERENCES.get(name)
        if explain and explain(mine[name], theirs):
            report.add("event count", name, len(theirs), difference, example, explain.__doc__)
        else:
            report.add("event count", name, len(theirs), difference, example)
            compare_event_values(name, mine[name], theirs, report)


def add_missing_steam_ids(events):
    """In other_death the attacker is declared as a plain number instead of a
    player, so my tool prints only the slot. Look up the id from other events."""
    values = [e["values"] for group in events.values() for e in group]
    slots = {v[k]: v[k + "_steam_id"] for v in values for k in PLAYER_KEYS if k + "_steam_id" in v}
    for v in values:
        for key in PLAYER_KEYS.keys() & v.keys():
            v.setdefault(key + "_steam_id", slots.get(v[key]))


def compare_event_values(name, mine, theirs, report):
    # Events of one tick can be in a different order, so match them up by tick
    # and by how well the values agree.
    by_tick = defaultdict(list)
    for t in theirs:
        by_tick[t["tick"]].append(t)
    total, bad = 0, Counter()
    example = {}
    for event in mine:
        candidates = by_tick[event["tick"]]
        if not candidates:
            total += 1
            bad["tick"] += 1
            continue
        results = [event_differences(event["values"], c) for c in candidates]
        best = min(range(len(results)), key=lambda i: len(results[i][1]))
        checked, wrong = results[best]
        candidates.pop(best)
        total += checked
        for key, a, b in wrong:
            bad[key] += 1
            example.setdefault(key, f"mine {a!r}, oracle {b!r}" if "steam" not in key else "id")
    report.add("event values", name, total, sum(bad.values()),
               "; ".join(f"{k} x{n}: {example.get(k, '')}" for k, n in bad.items()))


def event_differences(values, theirs):
    checked, wrong = 0, []
    for key, value in values.items():
        if key.endswith("_steam_id") or key.endswith("_pawn"):
            continue
        if key in PLAYER_KEYS:
            column = PLAYER_KEYS[key] + "_steamid"
            value = values[key + "_steam_id"]
            value = None if value == "0" else value
        else:
            column = key
        if column not in theirs:
            continue
        other = theirs[column]
        if key == "hitgroup":
            value = HITGROUPS.get(value, value)
        checked += 1
        if not same(value, other):
            wrong.append((key, value, other))
    return checked, wrong


def compare_fields(parser, demo, every, report):
    rows = ours(demo, "props", "--every", str(every), *FIELDS)
    ticks = sorted({r["tick"] for r in rows})
    columns = []
    for mine, theirs in FIELDS.items():
        columns += list(theirs) if isinstance(theirs, tuple) else [theirs or mine]
    table = parser.parse_ticks(columns, ticks=ticks)
    theirs = {(r["tick"], str(r["steamid"])): r for r in table.to_dict("records")}
    total, bad, example, both = Counter(), Counter(), {}, 0
    empty = set(FIELDS)
    for row in rows:
        other = theirs.get((row["tick"], row["steam_id"]))
        if other is None or row["steam_id"] == "0":
            continue
        both += 1
        for field, column in FIELDS.items():
            value = row["values"].get(field)
            if isinstance(column, tuple):
                pairs = [(value[i] if value else None, other[c]) for i, c in enumerate(column)]
            else:
                pairs = [(value, other[column or field])]
            total[field] += 1
            if field in empty and not all(is_missing(b) for _, b in pairs):
                empty.discard(field)
            if not all(same(a, b) for a, b in pairs):
                bad[field] += 1
                example.setdefault(field, f"tick {row['tick']}: mine/oracle {pairs}")
    report.add("player rows", "at sampled ticks", len(theirs), len(theirs) - both)
    for field in FIELDS:
        report.add("field", field, total[field], bad[field], example.get(field, ""))
        # Nothing against nothing always matches, so a field that is always empty
        # in the oracle was not tested at all.
        report.add("field has values", field, 1, int(field in empty), "always empty in the oracle")


# Column of my ticks output -> the oracle's name and the allowed difference.
TICK_COLUMNS = {
    "x": ("X", 0.002), "y": ("Y", 0.002), "z": ("Z", 0.002),
    "pitch": ("pitch", 0.001), "yaw": ("yaw", 0.001),
    "health": ("health", 0), "armor": ("armor_value", 0),
    "helmet": ("has_helmet", 0), "defuser": ("has_defuser", 0),
    "weapon_id": ("item_def_idx", 0), "ammo": ("active_weapon_ammo", 0),
    "money": ("balance", 0), "equipment_value": ("current_equip_value", 0),
    "scoped": ("is_scoped", 0), "walking": ("is_walking", 0),
}
INVENTORY = {
    "flash": ["Flashbang"], "smoke": ["Smoke Grenade"], "he": ["High Explosive Grenade"],
    "fire": ["Molotov", "Incendiary Grenade"], "decoy": ["Decoy Grenade"],
    "has_bomb": ["C4 Explosive"],
}
END_REASONS = {
    "t_killed": "elimination", "ct_killed": "elimination", "bomb_exploded": "bomb_exploded",
    "bomb_defused": "bomb_defused", "time_ran_out": "time_ran_out",
    "t_surrender": "surrender", "ct_surrender": "surrender",
}


def compare_match(parser, demo, every, report):
    run = subprocess.run([BINARY, "match", demo], capture_output=True, check=True)
    match = json.loads(run.stdout)
    ids = [p["steam_id"] for p in match["players"]]
    compare_rounds(parser, match, ids, report)
    compare_shots(parser, match, ids, report)
    compare_damage(parser, demo, match, ids, report)
    compare_ticks(parser, demo, match, every, report)


def compare_rounds(parser, match, ids, report):
    mine = [(r["number"], r["end_tick"], r["winner"], r["reason"]) for r in match["rounds"]]
    ends = parser.parse_event("round_end")
    theirs = [(r["round"], r["tick"], r["winner"], END_REASONS.get(r["reason"], r["reason"]))
              for r in ends.to_dict("records")]
    wrong = [pair for pair in zip(mine, theirs) if pair[0] != pair[1]]
    bad = len(wrong) + abs(len(mine) - len(theirs))
    example = f"mine/oracle {wrong[:1]}, {len(mine)} and {len(theirs)} rounds" if bad else ""
    report.add("rounds", "number, end, winner, reason", len(theirs), bad, example)

    # Not start_balance: when overtime resets the money to 10000, the game leaves
    # that field at its old value. So take the money at the first tick instead.
    columns = {"start_money": ("money", "start_tick"), "side": ("team_num", "freeze_end_tick"),
               "equipment_value": ("CCSPlayerPawn.m_unFreezetimeEndEquipmentValue",
                                   "freeze_end_tick")}
    ticks = [r[k] for r in match["rounds"] for k in ("start_tick", "freeze_end_tick")]
    table = parser.parse_ticks(["balance", "cash_spent_this_round", "team_num",
                                columns["equipment_value"][0]], ticks=ticks)
    table["money"] = table["balance"] + table["cash_spent_this_round"]
    rows = {(r["tick"], str(r["steamid"])): r for r in table.to_dict("records")}
    for name, (column, when) in columns.items():
        total, bad, example = 0, 0, ""
        for r in match["rounds"]:
            for steam_id, player in zip(ids, r["players"]):
                other = rows.get((r[when], steam_id))
                if player is None or other is None:
                    continue
                value = {"T": 2, "CT": 3}[player[name]] if name == "side" else player[name]
                total += 1
                if not same(value, other[column]):
                    bad += 1
                    example = f"round {r['number']}: mine {value}, oracle {other[column]}"
        report.add("round economy", name, total, bad, example)


def compare_shots(parser, match, ids, report):
    theirs = parser.parse_event("fire_bullets")
    first = match["rounds"][0]["start_tick"]
    theirs = theirs[theirs["tick"] >= first]

    mine = sorted((s["tick"], ids[s["player"]], *s["angles"], s["inaccuracy"])
                  for s in match["shots"])
    others = sorted(zip(theirs["tick"], theirs["user_steamid"].astype(str), theirs["angles_x"],
                        theirs["angles_y"], theirs["inaccuracy"]))
    bad = [a for a, b in zip(mine, others)
           if a[:2] != b[:2] or not all(same(x, y) for x, y in zip(a[2:], b[2:]))]
    wrong = len(bad) + abs(len(mine) - len(others))
    report.add("shots", "tick, player, angles, inaccuracy", len(others), wrong,
               f"tick {bad[0][0]}" if bad else "")


def compare_damage(parser, demo, match, ids, report):
    """The oracle has no capped damage, but the game keeps its own total for the
    scoreboard. So this checks my numbers against the game."""
    field = "CCSPlayerController.CCSPlayerController_ActionTrackingServices.m_iDamage"
    last = match["rounds"][-1]["last_tick"]
    # Look a little earlier for players who left before the end.
    table = parser.parse_ticks([field], ticks=list(range(last - 64 * 30, last + 1, 64)))
    game = table.groupby("steamid")[field].max()
    dealt = Counter()
    for d in match["damage"]:
        if d["attacker"] is not None and not d["friendly"]:
            dealt[ids[d["attacker"]]] += d["health"]
    bad, example = 0, ""
    for steam_id, value in game.items():
        if dealt[str(steam_id)] != value:
            bad += 1
            example += f"mine {dealt[str(steam_id)]}, game {value}; "
    report.add("damage", "match total per player", len(game), bad, example)


def compare_ticks(parser, demo, match, every, report):
    import io

    import pandas as pd

    run = subprocess.run([BINARY, "ticks", demo, "--every", str(every)],
                         capture_output=True, check=True)
    mine = pd.read_csv(io.BytesIO(run.stdout), dtype={"steam_id": str}, keep_default_na=False)
    ticks = sorted(int(t) for t in mine["tick"].unique())
    wanted = [c for c, _ in TICK_COLUMNS.values()]
    theirs = parser.parse_ticks([*wanted, "last_place_name", "is_alive", "inventory", "team_num"],
                                ticks=ticks)
    theirs["steam_id"] = theirs["steamid"].astype(str)
    alive = theirs[theirs["is_alive"].fillna(False).astype(bool) & theirs["team_num"].isin([2, 3])
                   & (theirs["health"] > 0)]
    both = mine.merge(alive, on=["tick", "steam_id"], how="outer", indicator=True,
                      suffixes=("", "_oracle"))
    lonely = both[both["_merge"] != "both"]
    report.add("tick rows", "alive players", len(alive), len(lonely),
               str(lonely["_merge"].value_counts().to_dict()) if len(lonely) else "")
    both = both[both["_merge"] == "both"]

    def check(name, bad):
        example = f"tick {int(both.loc[bad, 'tick'].iloc[0])}" if bad.any() else ""
        report.add("tick values", name, len(both), int(bad.sum()), example)

    for column, (oracle, allowed) in TICK_COLUMNS.items():
        other = column + "_oracle" if oracle == column else oracle
        a, b = both[column].astype(float), both[other].astype(float)
        check(column, ~(((a - b).abs() <= allowed) | (b.isna() & (a == 0))))
    check("place", both["place"] != both["last_place_name"].fillna(""))
    throws = {(match["players"][g["player"]]["steam_id"], g["kind"], tick)
              for g in match["grenades"] for tick in range(g["throw_tick"], g["throw_tick"] + 64)}
    for column, items in INVENTORY.items():
        counts = both["inventory"].map(lambda inv: sum(i in items for i in inv))
        # After a throw the empty weapon stays in the inventory for a moment. I
        # count ammo, so I am one lower. This accepts that only if the player
        # threw a grenade of this kind less than a second ago.
        thrown = [(i, column, t) in throws for i, t in zip(both["steam_id"], both["tick"])]
        just_thrown = pd.Series(thrown, index=both.index) & (both[column] + 1 == counts)
        check(column, (both[column] != counts) & ~just_thrown)

    # The oracle has no velocity, so work it out from its positions. When a round
    # starts the players are moved to their spawns. That is not a velocity, and I
    # report 0 there, so on exactly those ticks 0 is what I expect.
    starts = {r["start_tick"] for r in match["rounds"]}
    before = parser.parse_ticks(["X", "Y", "Z"], ticks=[t - 1 for t in ticks])
    before["tick"] += 1
    before["steam_id"] = before["steamid"].astype(str)
    both = both.merge(before[["tick", "steam_id", "X", "Y", "Z"]], on=["tick", "steam_id"],
                      suffixes=("", "_before"))
    for axis in "XYZ":
        speed = (both[axis].astype(float) - both[axis + "_before"].astype(float)) * 64
        speed[both["tick"].isin(starts)] = 0
        check("vel_" + axis.lower(), (both["vel_" + axis.lower()] - speed).abs() > 0.1)


# My stat -> the counter that the game keeps for the scoreboard.
SCOREBOARD = {
    "kills": "m_iKills", "deaths": "m_iDeaths", "assists": "m_iAssists",
    "headshots": "m_iHeadShotKills", "damage": "m_iDamage",
    "utility_damage": "m_iUtilityDamage",
}


def compare_stats(parser, demo, report):
    """Checks my stats against the scoreboard, and the ones that are not on it
    against a second implementation that only uses data from the oracle."""
    run = subprocess.run([BINARY, "stats", demo, "--json"], capture_output=True, check=True)
    mine = {p["steam_id"]: p for p in json.loads(run.stdout)[0]["players"]}

    prefix = "CCSPlayerController.CCSPlayerController_ActionTrackingServices."
    last = int(parser.parse_event("round_end")["tick"].max())
    fields = [prefix + f for f in SCOREBOARD.values()]
    table = parser.parse_ticks(fields, ticks=list(range(last - 64 * 30, last + 1300, 64)))
    game = table.groupby(table["steamid"].astype(str))[fields].max()
    # Someone who disconnects in the freeze time dies on the scoreboard. My stats
    # only have rounds that a player took part in, so take those deaths out. If the
    # player comes back, the game restores the old numbers, so then don't.
    frozen = parser.parse_ticks(["is_freeze_period"], ticks=[int(t) for t in deaths_at(parser)])
    frozen = set(frozen[frozen["is_freeze_period"] == True]["tick"])  # noqa: E712
    later = parser.parse_ticks(["is_alive"], ticks=[
        int(t) for t in parser.parse_event("round_freeze_end")["tick"]])
    seen = later[later["is_alive"] == True].groupby("steamid")["tick"].max()  # noqa: E712
    seen.index = seen.index.astype(str)
    for d in parser.parse_event("player_death").to_dict("records"):
        if d["tick"] in frozen and seen.get(d["user_steamid"], 0) < d["tick"] < last:
            game.loc[d["user_steamid"], prefix + "m_iDeaths"] -= 1
    second = second_implementation(parser)
    for reference, names in ((game, SCOREBOARD), (second, None)):
        for name in names or second.columns:
            column = prefix + names[name] if names else name
            bad = [(p[name], int(reference.loc[i, column])) for i, p in mine.items()
                   if p[name] != reference.loc[i, column]]
            source = "scoreboard" if names else "second implementation"
            report.add("stats vs " + source, name, len(mine), len(bad),
                       f"mine/theirs {bad}" if bad else "")


def deaths_at(parser):
    return parser.parse_event("player_death")["tick"].unique()


def second_implementation(parser):
    import pandas as pd

    ends = parser.parse_event("round_end").sort_values("tick")
    freeze_ends = sorted(parser.parse_event("round_freeze_end")["tick"])
    deaths = parser.parse_event("player_death", player=["team_num"]).sort_values(
        "tick", kind="stable")
    starts = parser.parse_ticks(["team_num", "is_alive"], ticks=[int(t) for t in freeze_ends])
    starts["steamid"] = starts["steamid"].astype(str)
    out = defaultdict(Counter)

    for i, end in enumerate(ends.to_dict("records")):
        start = freeze_ends[i]
        stop = freeze_ends[i + 1] if i + 1 < len(freeze_ends) else 10**9
        here = starts[(starts["tick"] == start) & (starts["is_alive"] == True)]  # noqa: E712
        team = dict(zip(here["steamid"], here["team_num"]))
        winner = {"T": 2, "CT": 3}.get(end["winner"])
        kills = deaths[(deaths["tick"] >= start) & (deaths["tick"] < stop)].to_dict("records")
        for k in kills:
            k["enemy"] = (isinstance(k["attacker_steamid"], str) and
                          k["attacker_team_num"] != k["user_team_num"])

        good, dead = set(), set()
        for k in kills:
            if k["enemy"]:
                good.add(k["attacker_steamid"])
            helper = k["assister_steamid"]
            if isinstance(helper, str) and k["assister_team_num"] != k["user_team_num"]:
                good.add(helper)
            if k["tick"] <= end["tick"]:
                dead.add(k["user_steamid"])
        good |= set(team) - dead

        first = next((k for k in kills if k["enemy"]), None)
        if first:
            out["opening_kills"][first["attacker_steamid"]] += 1
            out["opening_deaths"][first["user_steamid"]] += 1
        avengers = {}
        for a, k in enumerate(kills):
            if not k["enemy"]:
                continue
            for b in range(a + 1, len(kills)):
                other = kills[b]
                if other["tick"] - k["tick"] > 5 * 64:
                    break
                if other["enemy"] and other["user_steamid"] == k["attacker_steamid"]:
                    out["traded_deaths"][k["user_steamid"]] += 1
                    good.add(k["user_steamid"])
                    avengers[b] = other["attacker_steamid"]
                    break
        for who in avengers.values():
            out["trade_kills"][who] += 1
        for who in team:
            out["rounds"][who] += 1
            out["kast_rounds"][who] += who in good

        # Clutches: go through the ticks with deaths and look who is left.
        left, seen = dict(team), set()
        for tick in sorted({k["tick"] for k in kills if k["tick"] <= end["tick"]}):
            for k in kills:
                if k["tick"] == tick:
                    left.pop(k["user_steamid"], None)
            for side in (2, 3):
                own = [p for p, t in left.items() if t == side]
                if len(own) == 1 and len(left) > 1 and side not in seen:
                    seen.add(side)
                    key = "clutches_won" if winner == side else "clutches_lost"
                    out[key][own[0]] += 1
    names = ["rounds", "kast_rounds", "opening_kills", "opening_deaths", "trade_kills",
             "traded_deaths", "clutches_won", "clutches_lost"]
    players = sorted(out["rounds"])
    return pd.DataFrame({n: [out[n][p] for p in players] for n in names}, index=players)


def in_play(match, kill):
    r = match["rounds"][kill["round"]]
    return r["freeze_end_tick"] <= kill["tick"] <= r["end_tick"]


def compare_review(parser, demo, report):
    """Works out three of the review rules again from the oracle's data, for every
    player, and compares which deaths are flagged and the distances."""
    match = json.loads(subprocess.run([BINARY, "match", demo], capture_output=True,
                                      check=True).stdout)
    kills = [k for k in match["kills"] if not k["friendly"] and k["attacker"] is not None
             and in_play(match, k)]
    ids = [p["steam_id"] for p in match["players"]]
    table = parser.parse_ticks(["X", "Y", "Z", "team_num", "is_alive", "inventory"],
                               ticks=sorted({k["tick"] - 1 for k in kills}))
    state = {(r["tick"], str(r["steamid"])): r for r in table.to_dict("records") if r["is_alive"]}
    deaths = parser.parse_event("player_death").to_dict("records")
    # The last grenade of a kind stays in the oracle's inventory for a moment
    # after it was thrown. Then the count is the same as right before the throw.
    names = {"weapon_flashbang": "Flashbang", "weapon_smokegrenade": "Smoke Grenade",
             "weapon_hegrenade": "High Explosive Grenade", "weapon_molotov": "Molotov",
             "weapon_incgrenade": "Incendiary Grenade"}
    throws = [(e["user_steamid"], names[e["weapon"]], e["tick"])
              for e in parser.parse_event("weapon_fire").to_dict("records")
              if e["weapon"] in names]
    table = parser.parse_ticks(["inventory"], ticks=sorted({t - 1 for _, _, t in throws}))
    held = {(r["tick"], str(r["steamid"])): r["inventory"] for r in table.to_dict("records")}

    theirs = {}
    for k in kills:
        tick, victim = k["tick"], ids[k["victim"]]
        me = state.get((tick - 1, victim))
        if me is None:
            continue
        near = [math.dist([me[a] for a in "XYZ"], [r[a] for a in "XYZ"])
                for (t, i), r in state.items()
                if t == tick - 1 and i != victim and r["team_num"] == me["team_num"]]
        end = match["rounds"][k["round"]]["last_tick"]
        killer = ids[k["attacker"]]
        traded = any(d["user_steamid"] == killer and tick <= d["tick"] <= min(tick + 320, end)
                     and d["attacker_steamid"] not in (None, killer) for d in deaths)
        grenades = [i for i in me["inventory"] if i in names.values()]
        for player, name, thrown in throws:
            if player == victim and tick - 64 < thrown < tick and name in grenades:
                if grenades.count(name) == held[(thrown - 1, player)].count(name):
                    grenades.remove(name)
        time = (tick - match["rounds"][k["round"]]["freeze_end_tick"]) / 64
        flags = set()
        if near and not traded:
            flags.add("untraded_death")
        if near and min(near) > 1000:
            flags.add("far_from_teammates")
        if len(grenades) >= 2 and time >= 20:
            flags.add("unused_utility")
        theirs[(tick, victim)] = (flags, min(near, default=0))

    checked = ("untraded_death", "far_from_teammates", "unused_utility")
    wrong, far, total, examples = Counter(), 0, 0, {}
    run = subprocess.run([BINARY, "review", demo, "--everyone"], capture_output=True, check=True)
    reviews = json.loads(run.stdout)
    for review in reviews:
        steam_id = ids[review["player"]]
        for death in review["deaths"]:
            if (death["tick"], steam_id) not in theirs:
                continue
            total += 1
            flags, near = theirs[(death["tick"], steam_id)]
            mine = {f["rule"]: f for f in death["flags"]}
            for rule in checked:
                if (rule in mine) != (rule in flags):
                    wrong[rule] += 1
                    examples[rule] = f"tick {death['tick']}: mine {rule in mine}"
            for flag in mine.values():
                for e in flag["evidence"]:
                    if e["name"] == "nearest teammate (units)" and abs(e["value"] - near) > 0.1:
                        far += 1
    report.add("review", "deaths found", len(theirs), len(theirs) - total)
    for rule in checked:
        report.add("review", rule, total, wrong[rule], examples.get(rule, ""))
    report.add("review", "nearest teammate distance", total, far)
    compare_rates(match, reviews, theirs, report)


def compare_rates(match, reviews, theirs, report):
    """The rates in the ranking, for each player against the other ones: how many
    deaths have the flag and how many the rule could judge. A trade or a distance
    needs a living teammate, so theirs has 0 for deaths without one."""
    ids = [p["steam_id"] for p in match["players"]]
    judged = Counter(ids[k["victim"]] for k in match["kills"]
                     if in_play(match, k))
    in_team = Counter(i for (_, i), (_, near) in theirs.items() if near)
    values, wrong, example = 0, 0, ""
    for review in reviews:
        player = ids[review["player"]]
        for x in review["ranking"]:
            rule = x["rule"]
            if rule in ("untraded_death", "far_from_teammates"):
                flagged = Counter(i for (_, i), (flags, _) in theirs.items() if rule in flags)
                want = [flagged[player], in_team[player],
                        flagged.total() - flagged[player], in_team.total() - in_team[player]]
            elif rule != "poor_buy":
                want = [None, judged[player], None, judged.total() - judged[player]]
            else:
                continue
            got = [x[side][n] for side in ("mine", "others") for n in ("count", "out_of")]
            for a, b in zip(want, got):
                if a is not None:
                    values += 1
                    if a != b:
                        wrong += 1
                        example = f"{rule}: mine {got}, oracle {want}"
    report.add("review", "counts and bases of the rates", values, wrong, example)


def compare(what, path, every):
    from demoparser2 import DemoParser

    parser = DemoParser(str(path))
    report = Report()
    if what == "events":
        compare_events(parser, path, report)
    elif what == "match":
        compare_match(parser, path, every, report)
    elif what == "stats":
        compare_stats(parser, path, report)
    elif what == "review":
        compare_review(parser, path, report)
    else:
        compare_fields(parser, path, every, report)
    return report.rows


def free_workers():
    """At most 6, because each job holds a whole demo in memory twice."""
    return max(1, min(6, (os.cpu_count() or 2) // 2))


def print_report(rows, verbose):
    """Prints the differences and a summary. Returns True if any is unexplained."""
    summary = defaultdict(lambda: [0, 0, 0])
    for check, item, total, bad, example, known in rows:
        counts = summary[check]
        counts[0] += total
        counts[2 if known else 1] += bad
        if bad or verbose:
            status = "KNOWN" if bad and known else "DIFF" if bad else "ok"
            print(f"  {status:5} {check}: {item}: {bad} of {total} differ. {example}")
            if bad and known:
                print("        " + " ".join(known.split()))
    for check, (total, bad, known) in summary.items():
        print(f"  {check}: {total} compared, {bad} unexplained, {known} known")
    return any(bad for _, bad, _ in summary.values())


def main():
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("demos", nargs="+")
    args.add_argument("--every", type=int, default=64,
                      help="compare fields every N ticks (I use 16 to sign off a milestone)")
    args.add_argument("--verbose", action="store_true", help="also list checks that passed")
    args = args.parse_args()

    config = ROOT / "demos.local.json"
    names = json.loads(config.read_text()) if config.exists() else {}
    paths = {d: ROOT / names[d] if d in names else Path(d) for d in args.demos}

    failed = False
    with ProcessPoolExecutor(max_workers=free_workers()) as pool:
        jobs = [
            (name, [pool.submit(compare, what, path, args.every)
                    for what in ("fields", "events", "match", "stats", "review")])
            for name, path in paths.items()
        ]
        for name, parts in jobs:
            print(f"\n== {name}")
            rows = [row for part in parts for row in part.result()]
            failed |= print_report(rows, args.verbose)
    print("\nFAILED" if failed else "\nPASSED")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
