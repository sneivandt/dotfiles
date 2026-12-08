#!/usr/bin/env python3
"""NetworkManager queries and explicit actions for the network popup."""

from concurrent.futures import ThreadPoolExecutor
import contextlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import uuid

BSSID_RE = re.compile(r"^[0-9A-Fa-f]{2}(?::[0-9A-Fa-f]{2}){5}$")


class NetworkError(Exception):
    pass


def records(text, columns=None):
    """nmcli terse output escapes both separators and literal backslashes."""
    rows = []
    for line in text.split("\n"):
        if not line:
            continue
        fields, field, escaped = [], [], False
        for char in line:
            if escaped:
                field.append(char)
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == ":":
                fields.append("".join(field))
                field = []
            else:
                field.append(char)
        if escaped:
            raise NetworkError("NetworkManager returned an incomplete record.")
        fields.append("".join(field))
        if columns is not None and len(fields) != columns:
            raise NetworkError("NetworkManager returned an unsupported record.")
        rows.append(fields)
    return rows


def key_value_records(text):
    """nmcli terse multiline output emits raw KEY:VALUE lines without escaping."""
    rows = []
    for line in text.split("\n"):
        if not line:
            continue
        key, sep, value = line.partition(":")
        if not sep:
            raise NetworkError("NetworkManager returned an unsupported record.")
        rows.append([key, value])
    return rows


def nmcli(args, timeout=15, stdin=None):
    try:
        return subprocess.run(
            ["nmcli", "--colors", "no", "--terse", "--escape", "yes", *args],
            input=stdin,
            stdin=subprocess.DEVNULL if stdin is None else None,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            env={**os.environ, "LC_ALL": "C.UTF-8"},
            timeout=timeout,
            check=False,
        )
    except FileNotFoundError:
        raise NetworkError("NetworkManager's nmcli command is not installed.") from None
    except OSError:
        raise NetworkError(
            "Could not start NetworkManager's nmcli command. Check permissions."
        ) from None
    except subprocess.TimeoutExpired:
        raise NetworkError("NetworkManager did not respond in time. Try again.") from None


def query(args, columns=None, missing_ok=False, multiline=False):
    result = nmcli(args)
    if missing_ok and result.returncode == 10:
        return []
    if result.returncode:
        raise NetworkError(
            "Could not read NetworkManager state. Check that the service is running."
        )
    if multiline:
        return key_value_records(result.stdout)
    return records(result.stdout, columns)


PROFILE_CACHE_TTL = 60
PROFILE_FETCH_WORKERS = 4
PROFILE_FIELDS = (
    "connection.interface-name",
    "802-11-wireless.ssid",
    "802-11-wireless.hidden",
    "802-11-wireless.bssid",
    "802-11-wireless-security.key-mgmt",
)


def profile_cache_path():
    base = os.environ.get("XDG_CACHE_HOME")
    directory = Path(base) if base and Path(base).is_absolute() else Path.home() / ".cache"
    return directory / "quickshell-network" / "profiles.json"


def invalidate_profiles():
    # This advisory cache always expires, even if invalidation is unavailable.
    with contextlib.suppress(OSError):
        profile_cache_path().unlink(missing_ok=True)


def read_profile_cache(path, inventory, now):
    try:
        cached = json.loads(path.read_text(encoding="utf-8"))
        profiles = cached["profiles"]
        if (
            cached["version"] != 1
            or cached["inventory"] != inventory
            or type(cached["updated"]) not in (int, float)
            or not 0 <= now - cached["updated"] < PROFILE_CACHE_TTL
            or not isinstance(profiles, list)
        ):
            return None
        for profile in profiles:
            if (
                not isinstance(profile, dict)
                or not all(
                    isinstance(profile.get(key), str)
                    for key in ("name", "uuid", "ssid", "device", "bssid", "key")
                )
                or not isinstance(profile.get("hidden"), bool)
            ):
                return None
        if sorted((p["name"], p["uuid"]) for p in profiles) != sorted(
            (name, uuid) for name, uuid, _ in inventory
        ):
            return None
        return profiles
    except (OSError, ValueError, KeyError, TypeError):
        return None


def write_profile_cache(path, inventory, profiles, now):
    temporary = None
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.NamedTemporaryFile(
            mode="w", encoding="utf-8", dir=path.parent, prefix=".profiles-", delete=False
        ) as output:
            temporary = Path(output.name)
            json.dump(
                {"version": 1, "inventory": inventory, "profiles": profiles, "updated": now}, output
            )
        os.replace(temporary, path)
    except OSError:
        pass  # Caching must not make an otherwise successful status query fail.
    finally:
        if temporary is not None:
            with contextlib.suppress(OSError):
                temporary.unlink(missing_ok=True)


def _fetch_wifi_profile(entry):
    name, uuid, _ = entry
    rows = query(
        ["-f", ",".join(PROFILE_FIELDS), "connection", "show", "uuid", uuid],
        missing_ok=True,
        multiline=True,
    )
    if not rows:
        return None
    settings = dict(rows)
    return {
        "name": name,
        "uuid": uuid,
        "ssid": settings.get(PROFILE_FIELDS[1], ""),
        "device": settings.get(PROFILE_FIELDS[0], ""),
        "hidden": settings.get(PROFILE_FIELDS[2]) == "yes",
        "bssid": settings.get(PROFILE_FIELDS[3], "").upper(),
        "key": settings.get(PROFILE_FIELDS[4], ""),
    }


def wifi_profiles():
    inventory = sorted(
        row
        for row in query(["-f", "NAME,UUID,TYPE", "connection", "show"], 3)
        if row[2] == "802-11-wireless"
    )
    path, now = profile_cache_path(), time.time()
    cached = read_profile_cache(path, inventory, now)
    if cached is not None:
        return cached
    if len(inventory) <= 1:
        fetched = [_fetch_wifi_profile(entry) for entry in inventory]
    else:
        workers = min(PROFILE_FETCH_WORKERS, len(inventory))
        with ThreadPoolExecutor(max_workers=workers) as pool:
            fetched = list(pool.map(_fetch_wifi_profile, inventory))
    profiles = [entry for entry in fetched if entry is not None]
    complete = len(profiles) == len(inventory)
    if complete:
        write_profile_cache(path, inventory, profiles, now)
    return profiles


def security_kind(security):
    security = security.upper()
    if "802.1X" in security or "EAP" in security:
        return "enterprise"
    if "WEP" in security:
        return "legacy"
    if "OWE" in security:
        return "owe"
    if "WPA" in security:
        return "personal"
    if security in ("", "--"):
        return "open"
    return "unknown"


def profile_kind(profile):
    key = profile["key"]
    if key in ("wpa-psk", "sae"):
        return "personal"
    if key in ("wpa-eap", "wpa-eap-suite-b-192", "ieee8021x"):
        return "enterprise"
    if key == "owe":
        return "owe"
    if key == "none":
        return "legacy"
    return "open" if not key else "unknown"


def label_saved_choices(networks, profiles_by_id):
    groups = {}
    for row in networks:
        if row["saved"]:
            groups.setdefault((row["device"], row["name"]), []).append(row)
    for choices in groups.values():
        if len(choices) < 2:
            continue
        # Use the saved pin, not the strongest AP from this particular scan.
        for field in ("name", "bssid", "uuid"):
            labels = [profiles_by_id[row["uuid"]][field] for row in choices]
            if all(labels) and len(set(labels)) == len(choices):
                for row, label in zip(choices, labels, strict=True):
                    row["profileLabel"] = label
                break


def build_networks(aps, adapters, profiles, active_by_device):
    grouped = {}
    profiles_by_id = {profile["uuid"]: profile for profile in profiles}
    usable = {adapter["name"] for adapter in adapters if adapter["managed"]}
    for in_use, ssid, bssid, signal, security, device in aps:
        if device not in usable:
            continue
        kind = security_kind(security)
        matching = [
            profile
            for profile in profiles
            if profile["ssid"] == ssid
            and (not profile["device"] or profile["device"] == device)
            and (not profile["bssid"] or profile["bssid"] == bssid.upper())
            and profile_kind(profile) == kind
        ]
        try:
            signal_strength = max(0, min(100, int(signal or "0")))
        except ValueError:
            raise NetworkError("NetworkManager returned invalid Wi-Fi signal data.") from None
        # The in-use flag and active UUID identify a hidden AP even when
        # the scan omits its SSID. Keep other hidden APs independent.
        active_profile = profiles_by_id.get(active_by_device.get(device)) if in_use == "*" else None
        hidden = not ssid
        if hidden and active_profile and active_profile["ssid"]:
            matching = [active_profile]
            ssid = active_profile["ssid"]
        ap = {
            "name": ssid or "Hidden network",
            "ssid": ssid,
            "bssid": bssid,
            "device": device,
            "signal": signal_strength,
            "security": "Open" if kind == "open" else security,
            "hidden": hidden,
            "requiresSsid": not ssid,
            "protected": kind == "personal",
            "advanced": kind in ("enterprise", "legacy", "unknown"),
            "available": True,
        }
        ap_id = device + "/ap/" + ("ssid/" + ssid if ssid else "bssid/" + bssid) + "/" + kind
        for profile in matching or [None]:
            uuid = profile["uuid"] if profile else ""
            entry = {
                **ap,
                "id": device + "/saved/" + uuid if profile else ap_id,
                "active": in_use == "*"
                and (profile is None or uuid == active_by_device.get(device)),
                "saved": profile is not None,
                "uuid": uuid,
            }
            previous = grouped.get(entry["id"])
            if previous is None or (entry["active"], entry["signal"]) > (
                previous["active"],
                previous["signal"],
            ):
                grouped[entry["id"]] = entry
    networks = list(grouped.values())
    represented = {(entry["device"], entry["uuid"]) for entry in networks if entry["saved"]}
    for profile in profiles:
        for device in usable:
            if profile["device"] and profile["device"] != device:
                continue
            if (device, profile["uuid"]) in represented:
                continue
            kind = profile_kind(profile)
            networks.append(
                {
                    "id": device + "/saved/" + profile["uuid"],
                    "name": profile["ssid"] or profile["name"],
                    "ssid": profile["ssid"],
                    "bssid": profile["bssid"],
                    "device": device,
                    "signal": 0,
                    "security": {"personal": "WPA", "open": "Open", "owe": "OWE"}.get(
                        kind, "Advanced security"
                    ),
                    "active": profile["uuid"] == active_by_device.get(device),
                    "saved": True,
                    "uuid": profile["uuid"],
                    "hidden": profile["hidden"],
                    "requiresSsid": False,
                    "protected": kind == "personal",
                    "advanced": kind in ("enterprise", "legacy", "unknown"),
                    "available": False,
                }
            )
    label_saved_choices(networks, profiles_by_id)
    return sorted(
        networks,
        key=lambda entry: (
            not entry["active"],
            not entry["available"],
            -entry["signal"],
            entry["name"].casefold(),
            entry["device"],
        ),
    )


def status(*, detailed=True):
    general = query(["-f", "STATE,CONNECTIVITY,WIFI,WIFI-HW", "general", "status"], 4)
    if len(general) != 1:
        raise NetworkError("NetworkManager status is unavailable.")
    devices = query(["-f", "DEVICE,TYPE,STATE,CONNECTION,CON-UUID", "device", "status"], 5)
    connections = [
        {"name": name, "type": kind, "device": device, "uuid": uuid}
        for device, kind, state, name, uuid in devices
        if state == "connected"
        or (
            state.startswith("connected (")
            and kind in ("ethernet", "wifi", "gsm", "cdma", "tun", "wireguard")
        )
    ]
    connections.sort(key=lambda connection: {"ethernet": 0, "wifi": 1}.get(connection["type"], 2))
    primary = connections[0] if connections else {}
    summary = {
        "connected": general[0][0].startswith("connected"),
        "connectionName": primary.get("name", ""),
        "connectionType": primary.get("type", ""),
    }
    if not detailed:
        return summary

    adapters = [
        {"name": device, "managed": state != "unmanaged", "state": state}
        for device, kind, state, _, _ in devices
        if kind == "wifi"
    ]
    wifi_enabled = general[0][2] == "enabled"
    profiles = wifi_profiles() if adapters else []
    aps = (
        query(
            [
                "-f",
                "IN-USE,SSID,BSSID,SIGNAL,SECURITY,DEVICE",
                "device",
                "wifi",
                "list",
                "--rescan",
                "no",
            ],
            6,
        )
        if adapters and wifi_enabled
        else []
    )
    return {
        **summary,
        "deviceName": primary.get("device", ""),
        "connections": connections,
        "connectivity": general[0][1],
        "wifiEnabled": wifi_enabled,
        "wifiHardwareEnabled": general[0][3] == "enabled",
        "wifiAvailable": bool(adapters),
        "adapters": adapters,
        "networks": build_networks(
            aps, adapters, profiles, {item["device"]: item["uuid"] for item in connections}
        ),
    }


def action_error(code):
    return {
        3: "The operation timed out. Check the signal and try again.",
        4: "Connection failed. Check the password, signal, or saved profile.",
        7: "The requested network operation failed. Check permissions or the saved profile.",
        8: "NetworkManager is not running.",
        10: "The network or adapter is no longer available. Refresh and try again.",
    }.get(
        code,
        "NetworkManager could not complete the operation. Check permissions or use Advanced settings.",
    )


def request_string(values, field):
    value = values.get(field, "")
    if not isinstance(value, str):
        raise NetworkError(f"Network request field '{field}' must be text.")
    if "\0" in value:
        raise NetworkError(f"Network request field '{field}' cannot contain NUL characters.")
    try:
        value.encode("utf-8")
    except UnicodeEncodeError:
        raise NetworkError(f"Network request field '{field}' contains invalid Unicode.") from None
    return value


def password_file_value(password):
    # NM 1.58 decodes C escapes and strips unescaped boundary whitespace.
    # Three-digit octal UTF-8 bytes preserve both without any literal whitespace.
    return "".join(f"\\{byte:03o}" for byte in password.encode("utf-8"))


def _action_result(result):
    return {
        "ok": result.returncode == 0,
        "error": "" if result.returncode == 0 else action_error(result.returncode),
    }


def _action_wifi(request):
    if not isinstance(request.get("enabled"), bool):
        raise NetworkError("The Wi-Fi enabled value must be true or false.")
    invalidate_profiles()
    return _action_result(
        nmcli(["--wait", "10", "radio", "wifi", "on" if request["enabled"] else "off"])
    )


def _action_scan():
    devices = query(["-f", "DEVICE,TYPE,STATE", "device", "status"], 3)
    adapters = [
        device
        for device, kind, state in devices
        if kind == "wifi" and state not in ("unmanaged", "unavailable")
    ]
    if not adapters:
        raise NetworkError(
            "No available, managed Wi-Fi adapter can scan. Check Wi-Fi or Advanced settings."
        )
    failures = []
    for device in adapters:
        try:
            result = nmcli(["--wait", "10", "device", "wifi", "rescan", "ifname", device])
        except NetworkError as error:
            failures.append(f"{device} ({error})")
            continue
        if result.returncode:
            failures.append(device)
    if failures:
        raise NetworkError(
            "Rescan failed on " + ", ".join(failures) + ". Cached networks are still shown."
        )
    return {"ok": True}


def _action_disconnect(request):
    network = request.get("network")
    if not isinstance(network, dict):
        raise NetworkError("A disconnect request must include a network object.")
    device = request_string(network, "device")
    if not device:
        raise NetworkError("Choose a Wi-Fi adapter to disconnect.")
    invalidate_profiles()
    result = nmcli(["--wait", "15", "device", "disconnect", device], timeout=25)
    invalidate_profiles()
    return _action_result(result)


def _action_connect(request):
    network = request.get("network")
    if not isinstance(network, dict):
        raise NetworkError("A connection request must include a network object.")
    network = {
        **network,
        **{field: request_string(network, field) for field in ("device", "uuid", "bssid", "ssid")},
    }
    for field in ("advanced", "hidden", "requiresSsid", "protected"):
        if not isinstance(network.get(field, False), bool):
            raise NetworkError(f"Network request field '{field}' must be true or false.")
    password = request_string(request, "password")
    submitted_ssid = request_string(request, "ssid")
    request.pop("password", None)
    if network.get("advanced"):
        raise NetworkError(
            "This network needs Advanced settings for enterprise or legacy security."
        )
    ssid = submitted_ssid if network.get("requiresSsid") else network["ssid"]
    if any(char in password for char in "\n\r"):
        raise NetworkError("Passwords cannot contain line breaks.")
    if not network.get("device"):
        raise NetworkError("Choose a Wi-Fi adapter first.")
    stdin = None
    if network.get("uuid"):
        args = [
            "--wait",
            "45",
            "connection",
            "up",
            "uuid",
            network["uuid"],
            "ifname",
            network["device"],
        ]
        if network.get("bssid"):
            args.extend(["ap", network["bssid"]])
        if password:
            args.extend(["passwd-file", "/dev/stdin"])
            stdin = "802-11-wireless-security.psk:" + password_file_value(password) + "\n"
    else:
        if not ssid:
            raise NetworkError("Enter the hidden network's name.")
        if not network.get("hidden") and not network["bssid"]:
            raise NetworkError("The network access point is missing. Refresh and try again.")
        if network.get("protected") and not password:
            raise NetworkError("Enter the Wi-Fi password.")
        if network.get("hidden") and BSSID_RE.fullmatch(ssid):
            return _connect_hidden_bssid_ssid(network, ssid, password)
        args = ["--wait", "45"]
        if password:
            args.append("--ask")
            stdin = password + "\n"
        args.extend(
            [
                "device",
                "wifi",
                "connect",
                ssid if network.get("hidden") else network["bssid"],
                "ifname",
                network["device"],
            ]
        )
        if network.get("hidden"):
            if network.get("bssid"):
                args.extend(["bssid", network["bssid"]])
            args.extend(["hidden", "yes"])
    # Secrets only cross anonymous stdin pipes. Never emit nmcli's interactive
    # output or diagnostics: some failure paths may contain user input.
    invalidate_profiles()
    result = nmcli(args, timeout=55, stdin=stdin)
    invalidate_profiles()
    password = stdin = ""
    return {
        **_action_result(result),
        "needsPassword": result.returncode in (4, 7) and network.get("protected", False),
    }


def _connect_hidden_bssid_ssid(network, ssid, password):
    # `nmcli device wifi connect <arg>` treats a MAC-formatted argument as a BSSID.
    # Create an explicit hidden Wi-Fi profile so NetworkManager keeps the literal SSID.
    profile_uuid = str(uuid.uuid4())
    add_args = [
        "connection",
        "add",
        "type",
        "wifi",
        "ifname",
        network["device"],
        "con-name",
        ssid,
        "uuid",
        profile_uuid,
        "ssid",
        ssid,
        "802-11-wireless.hidden",
        "yes",
    ]
    if network.get("bssid"):
        add_args.extend(["802-11-wireless.bssid", network["bssid"]])
    if password:
        add_args.extend(["wifi-sec.key-mgmt", "wpa-psk", "wifi-sec.psk-flags", "2"])
    invalidate_profiles()
    added = nmcli(add_args, timeout=15)
    if added.returncode != 0:
        invalidate_profiles()
        password = ""
        return {**_action_result(added), "needsPassword": False}
    up_args = [
        "--wait",
        "45",
        "connection",
        "up",
        "uuid",
        profile_uuid,
        "ifname",
        network["device"],
    ]
    if network.get("bssid"):
        up_args.extend(["ap", network["bssid"]])
    stdin = ""
    if password:
        up_args.extend(["passwd-file", "/dev/stdin"])
        stdin = "802-11-wireless-security.psk:" + password_file_value(password) + "\n"
    result = nmcli(up_args, timeout=55, stdin=stdin)
    password = stdin = ""
    if result.returncode != 0:
        nmcli(["connection", "delete", "uuid", profile_uuid], timeout=15)
    invalidate_profiles()
    return {
        **_action_result(result),
        "needsPassword": result.returncode in (4, 7) and network.get("protected", False),
    }


def action(request):
    if not isinstance(request, dict):
        raise NetworkError("The network request must be a JSON object.")
    operation = request.get("operation")
    if not isinstance(operation, str):
        raise NetworkError("The network request must specify an operation as text.")
    if operation == "wifi":
        return _action_wifi(request)
    if operation == "scan":
        return _action_scan()
    if operation == "disconnect":
        return _action_disconnect(request)
    if operation == "connect":
        return _action_connect(request)
    raise NetworkError("Unknown network operation.")


def main():
    try:
        if sys.argv[1:] in (["summary"], ["status"]):
            result = {"ok": True, "state": status(detailed=sys.argv[1] == "status")}
        elif sys.argv[1:] == ["action"]:
            result = action(json.loads(sys.stdin.readline(65536)))
        else:
            raise NetworkError("Unknown network helper command.")
    except NetworkError as error:
        result = {"ok": False, "error": str(error)}
    except json.JSONDecodeError:
        result = {"ok": False, "error": "The network request is not valid JSON."}
    except UnicodeError:
        result = {"ok": False, "error": "The network request contains invalid text encoding."}
    except OSError:
        result = {
            "ok": False,
            "error": "Could not read the network request or communicate with NetworkManager.",
        }
    print(json.dumps(result, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
