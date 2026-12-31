"""Market parsing and isolated cache lifecycle; never query the live market."""

import contextlib
import copy
import http.client
import importlib.util
import io
import json
import os
from pathlib import Path
import select
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[4] / "symlinks/config/quickshell/helpers/stocks.py"
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("stocks", SCRIPT)
stocks = importlib.util.module_from_spec(spec)
spec.loader.exec_module(stocks)

PAYLOAD = {
    "chart": {
        "result": [
            {
                "meta": {
                    "regularMarketPrice": 110,
                    "regularMarketChangePercent": 5.5,
                    "shortName": "Test Instrument ",
                    "fiftyTwoWeekLow": 70,
                    "fiftyTwoWeekHigh": 120,
                },
                "timestamp": [1000, 2000, 3000, 4000],
                "indicators": {"quote": [{"close": [80, None, 100, 110]}]},
            }
        ]
    },
}


class QuoteTests(unittest.TestCase):
    def parse(self, payload):
        return stocks.parse_quote(payload, "TEST", "Fallback", "$", 5000)

    def test_quote_history_and_metadata(self):
        fixture = Path(__file__).resolve().parents[1] / "qml/fixtures/Market.js"
        expected = json.loads(fixture.read_text(encoding="utf-8").removeprefix("var quote = "))
        self.assertEqual(self.parse(PAYLOAD), expected)

    def test_history_and_change_start_at_the_first_dated_price(self):
        payload = copy.deepcopy(PAYLOAD)
        payload["chart"]["result"][0]["timestamp"][0] = None
        quote = self.parse(payload)
        self.assertEqual(quote["historyStart"], 3000)
        self.assertEqual(quote["history"], [100, 110])
        self.assertEqual(quote["yearChange"], 10)

    def test_missing_history_and_metadata_fall_back(self):
        payload = {
            "chart": {
                "result": [
                    {
                        "meta": {
                            "regularMarketPrice": 10,
                            "regularMarketChangePercent": 0,
                        }
                    }
                ]
            }
        }
        quote = self.parse(payload)
        self.assertEqual(quote["name"], "Fallback")
        self.assertEqual(quote["history"], [10])
        self.assertEqual(quote["historyStart"], 5000)
        self.assertEqual(quote["yearLow"], 10)
        self.assertEqual(quote["yearHigh"], 10)

    def test_fallback_range_includes_prices_beyond_the_weekly_closes(self):
        payload = copy.deepcopy(PAYLOAD)
        meta = payload["chart"]["result"][0]["meta"]
        del meta["fiftyTwoWeekLow"], meta["fiftyTwoWeekHigh"]
        for price, low, high in ((75, 75, 110), (115, 80, 115)):
            with self.subTest(price=price):
                meta["regularMarketPrice"] = price
                quote = self.parse(payload)
                self.assertEqual((quote["yearLow"], quote["yearHigh"]), (low, high))

    def test_null_or_empty_chart_history_falls_back_to_price(self):
        cases = [
            ("null indicators", {"indicators": None}, [110], 5000),
            ("null quote list", {"indicators": {"quote": None}}, [110], 5000),
            ("empty quote list", {"indicators": {"quote": []}}, [110], 5000),
            ("null quote entry", {"indicators": {"quote": [None]}}, [110], 5000),
            ("null close list", {"indicators": {"quote": [{"close": None}]}}, [110], 5000),
            ("null timestamps", {"timestamp": None}, [80, 100, 110], 5000),
            (
                "null close and timestamps",
                {"indicators": {"quote": [{"close": None}]}, "timestamp": None},
                [110],
                5000,
            ),
        ]
        for label, overrides, expected_history, expected_start in cases:
            with self.subTest(case=label):
                payload = copy.deepcopy(PAYLOAD)
                payload["chart"]["result"][0].update(overrides)
                quote = self.parse(payload)
                self.assertEqual(quote["history"], expected_history)
                self.assertEqual(quote["historyStart"], expected_start)

    def test_invalid_price_never_reaches_ui(self):
        for price in (None, "110", True, float("nan"), float("inf")):
            payload = copy.deepcopy(PAYLOAD)
            payload["chart"]["result"][0]["meta"]["regularMarketPrice"] = price
            with self.subTest(price=price), self.assertRaises(ValueError):
                self.parse(payload)

    def test_fetch_uses_bounded_https_request(self):
        class FakeResponse:
            def __init__(self, body):
                self._body = body

            def __enter__(self):
                return self

            def __exit__(self, *args):
                return False

            def read(self, size=-1):
                return self._body[:size] if size >= 0 else self._body

        encoded = json.dumps(PAYLOAD).encode("utf-8")
        with patch.object(
            stocks.urllib.request, "urlopen", return_value=FakeResponse(encoded)
        ) as urlopen:
            quote = stocks.fetch_quote("TEST", "TEST", "Fallback", "$", 5000)
        self.assertEqual(quote["price"], 110)
        request = urlopen.call_args.args[0]
        self.assertEqual(
            request.full_url,
            "https://query1.finance.yahoo.com/v8/finance/chart/TEST?interval=1wk&range=1y",
        )
        self.assertEqual(request.get_header("User-agent"), "Mozilla/5.0")
        self.assertEqual(urlopen.call_args.kwargs["timeout"], stocks.FETCH_TIMEOUT)

        oversized = b"x" * (stocks.MAX_RESPONSE_BYTES + 10)
        with (
            patch.object(stocks.urllib.request, "urlopen", return_value=FakeResponse(oversized)),
            self.assertRaises(ValueError),
        ):
            stocks.fetch_quote("TEST", "TEST", "Fallback", "$", 5000)


@unittest.skipUnless(sys.platform == "linux", "Linux desktop cache uses flock")
class StocksCacheTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.cache = Path(temporary.name)
        self.path = self.cache / "quotes.json"
        self.lock = self.cache / "quotes-prices.flock"
        self.cached = {
            "version": stocks.CACHE_VERSION,
            "quotes": [
                {
                    **stocks.parse_quote(PAYLOAD, symbol, name, prefix, 5000),
                    "query": query,
                    "updated": 1,
                }
                for query, symbol, name, prefix in stocks.QUOTES
            ],
            "updated": 1,
        }
        self.fetch = unittest.mock.Mock(side_effect=OSError("offline"))

    def write_cache(self, stale=True):
        if not stale:
            self.cached["updated"] = int(time.time())
            for quote in self.cached["quotes"]:
                quote["updated"] = self.cached["updated"]
        self.path.write_text(json.dumps(self.cached))
        if stale:
            os.utime(self.path, (1, 1))

    def test_busy_lock_returns_stale_cache_without_fetching(self):
        self.write_cache()
        with self.lock.open("a") as owner:
            stocks.fcntl.flock(owner, stocks.fcntl.LOCK_EX | stocks.fcntl.LOCK_NB)
            result = stocks.quotes(self.cache, self.fetch)
        self.assertEqual(result, {"quotes": self.cached["quotes"], "updated": 1})
        self.fetch.assert_not_called()

    def test_busy_lock_without_cache_returns_empty(self):
        with self.lock.open("a") as owner:
            stocks.fcntl.flock(owner, stocks.fcntl.LOCK_EX | stocks.fcntl.LOCK_NB)
            self.assertEqual(stocks.quotes(self.cache, self.fetch), {"quotes": [], "updated": 0})
        self.fetch.assert_not_called()

    def test_force_busy_lock_reports_refresh_in_progress(self):
        with self.lock.open("a") as owner:
            stocks.fcntl.flock(owner, stocks.fcntl.LOCK_EX | stocks.fcntl.LOCK_NB)
            empty_result = stocks.quotes(self.cache, self.fetch, force=True)
            self.assertEqual(empty_result["quotes"], [])
            self.assertIn("already in progress", empty_result["error"])
            self.write_cache()
            cached_result = stocks.quotes(self.cache, self.fetch, force=True)
            self.assertEqual(cached_result["quotes"], self.cached["quotes"])
            self.assertIn("already in progress", cached_result["error"])
            self.assertIn("Showing cached prices", cached_result["error"])
        self.fetch.assert_not_called()

    def test_main_force_busy_lock_exits_nonzero_with_cached_quotes(self):
        cache_dir = self.cache / "quickshell-stocks"
        cache_dir.mkdir()
        self.path = cache_dir / "quotes.json"
        self.lock = cache_dir / "quotes-prices.flock"
        self.write_cache()
        stdout, stderr = io.StringIO(), io.StringIO()
        with self.lock.open("a") as owner:
            stocks.fcntl.flock(owner, stocks.fcntl.LOCK_EX | stocks.fcntl.LOCK_NB)
            with (
                patch.dict(os.environ, {"XDG_CACHE_HOME": str(self.cache)}),
                contextlib.redirect_stdout(stdout),
                contextlib.redirect_stderr(stderr),
            ):
                code = stocks.main(["--force"])
        self.assertEqual(code, 1)
        self.assertIn("already in progress", stderr.getvalue())
        payload = json.loads(stdout.getvalue())
        self.assertEqual(payload["quotes"], self.cached["quotes"])
        self.assertIn("already in progress", payload["error"])

    def test_lock_errors_are_not_treated_as_contention(self):
        with (
            patch.object(stocks.fcntl, "flock", side_effect=OSError("lock failed")),
            self.assertRaises(OSError),
        ):
            stocks.quotes(self.cache, self.fetch)
        self.fetch.assert_not_called()

    def test_killed_owner_releases_lock_without_cleanup(self):
        code = (
            "import fcntl, sys; f = open(sys.argv[1], 'a'); "
            "fcntl.flock(f, fcntl.LOCK_EX); "
            "print('locked', flush=True); sys.stdin.read()"
        )
        owner = subprocess.Popen(
            [sys.executable, "-B", "-c", code, str(self.lock)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            readable, _, _ = select.select([owner.stdout], [], [], 5)
            self.assertTrue(readable, "Lock owner did not start")
            self.assertEqual(owner.stdout.readline(), "locked\n")
            stocks.quotes(self.cache, self.fetch)
            self.fetch.assert_not_called()
            owner.kill()
            owner.communicate(timeout=5)
            stocks.quotes(self.cache, self.fetch)
            self.assertEqual(self.fetch.call_count, len(stocks.QUOTES))
        finally:
            if owner.poll() is None:
                owner.kill()
            owner.communicate(timeout=5)

    def test_fresh_cache_needs_no_lock_or_fetch(self):
        self.write_cache(stale=False)
        self.assertEqual(stocks.quotes(self.cache, self.fetch)["updated"], self.cached["updated"])
        self.fetch.assert_not_called()
        self.assertFalse(self.lock.exists())

    def test_cached_quotes_use_current_prefix_even_if_refresh_is_unavailable(self):
        self.write_cache(stale=False)
        specs = [(q, s, n, "€") for q, s, n, _ in stocks.QUOTES]
        fresh = stocks.quotes(self.cache, self.fetch, configured=specs)
        self.fetch.assert_not_called()
        with self.lock.open("a") as owner:
            stocks.fcntl.flock(owner, stocks.fcntl.LOCK_EX | stocks.fcntl.LOCK_NB)
            busy = stocks.quotes(self.cache, self.fetch, force=True, configured=specs)
        offline = stocks.quotes(self.cache, self.fetch, force=True, configured=specs)
        for result in (fresh, busy, offline):
            self.assertEqual(result["quotes"], [dict(q, prefix="€") for q in self.cached["quotes"]])
        self.assertEqual(json.loads(self.path.read_text()), self.cached)

    def test_cached_fallback_name_tracks_config_without_replacing_provider_names(self):
        payload = copy.deepcopy(PAYLOAD)
        del payload["chart"]["result"][0]["meta"]["shortName"]
        _, symbol, name, prefix = stocks.QUOTES[0]
        self.cached["quotes"][0].update(stocks.parse_quote(payload, symbol, name, prefix, 5000))
        self.write_cache(stale=False)
        specs = [(q, s, "New name", p) for q, s, _, p in stocks.QUOTES]
        result = stocks.quotes(self.cache, self.fetch, configured=specs)
        self.fetch.assert_not_called()
        self.assertEqual(result["quotes"][0]["name"], "New name")
        self.assertEqual(result["quotes"][1]["name"], "Test Instrument")

    def test_removing_and_reordering_symbols_updates_fresh_cache_without_fetching(self):
        self.write_cache(stale=False)
        reordered = tuple(reversed(stocks.QUOTES))
        result = stocks.quotes(self.cache, self.fetch, configured=reordered)
        self.fetch.assert_not_called()
        self.assertEqual([q["symbol"] for q in result["quotes"]], [s[1] for s in reordered])
        self.assertEqual(json.loads(self.path.read_text()), result)
        self.assertIsNotNone(stocks.fresh_cache(self.path, time.time(), configured=reordered))

        subset = (stocks.QUOTES[2], stocks.QUOTES[0])
        result = stocks.quotes(self.cache, self.fetch, configured=subset)
        self.fetch.assert_not_called()
        self.assertEqual([q["symbol"] for q in result["quotes"]], [s[1] for s in subset])
        self.assertEqual(json.loads(self.path.read_text()), result)
        self.assertIsNotNone(stocks.fresh_cache(self.path, time.time(), configured=subset))

    def test_changing_query_for_same_symbol_invalidates_cached_quote(self):
        self.write_cache(stale=False)
        remapped = (("ETH-USD", "BTC", "Ether", "$"),)
        self.assertIsNone(stocks.fresh_cache(self.path, time.time(), configured=remapped))
        self.assertEqual(stocks.filter_cache(self.cached, remapped), {"quotes": [], "updated": 0})
        refreshed_fetch = unittest.mock.Mock(
            side_effect=lambda q, s, n, p, now: stocks.parse_quote(PAYLOAD, s, n, p, now)
        )
        result = stocks.quotes(self.cache, refreshed_fetch, configured=remapped)
        refreshed_fetch.assert_called_once()
        self.assertEqual(refreshed_fetch.call_args.args[0], "ETH-USD")
        self.assertEqual(result["quotes"][0]["query"], "ETH-USD")

    def test_fallback_cache_filters_and_orders_for_configured_symbols(self):
        self.write_cache(stale=True)
        by_symbol = {spec[1]: spec for spec in stocks.QUOTES}
        subset = (by_symbol["BTC"], by_symbol["MSFT"])
        unmatched = (("AAPL", "AAPL", "Apple", "$"),)

        # Lock contention returns only configured symbols in configured order.
        with self.lock.open("a") as owner:
            stocks.fcntl.flock(owner, stocks.fcntl.LOCK_EX | stocks.fcntl.LOCK_NB)
            locked = stocks.quotes(self.cache, self.fetch, configured=subset)
            self.assertEqual([q["symbol"] for q in locked["quotes"]], ["BTC", "MSFT"])
            self.assertEqual(locked["updated"], 1)
            empty_locked = stocks.quotes(self.cache, self.fetch, configured=unmatched)
            self.assertEqual(empty_locked, {"quotes": [], "updated": 0})
        self.fetch.assert_not_called()

        # Full fetch failure filters and orders the preserved stale cache without rewriting disk.
        failed = stocks.quotes(self.cache, self.fetch, configured=subset)
        self.assertEqual([q["symbol"] for q in failed["quotes"]], ["BTC", "MSFT"])
        self.assertEqual(failed["updated"], 1)
        self.assertEqual(json.loads(self.path.read_text()), self.cached)

        # main() OSError fallback filters and orders cached quotes for the custom config.
        config = self.cache / "stocks.json"
        config.write_text(
            json.dumps(
                {
                    "quotes": [
                        {"query": "BTC-USD", "symbol": "BTC", "name": "Bitcoin"},
                        {"query": "MSFT", "symbol": "MSFT", "name": "Microsoft"},
                        {"query": "AAPL", "symbol": "AAPL", "name": "Apple"},
                    ]
                }
            )
        )
        stdout, stderr = io.StringIO(), io.StringIO()
        with (
            patch.dict(
                os.environ,
                {"DOTFILES_STOCKS_CONFIG": str(config), "XDG_CACHE_HOME": str(self.cache)},
            ),
            patch.object(stocks, "quotes", side_effect=OSError("lock failed")),
            patch.object(stocks, "read_cache", return_value=self.cached),
            contextlib.redirect_stdout(stdout),
            contextlib.redirect_stderr(stderr),
        ):
            code = stocks.main()
        self.assertEqual(code, 1)
        payload = json.loads(stdout.getvalue())
        self.assertEqual([q["symbol"] for q in payload["quotes"]], ["BTC", "MSFT"])
        self.assertEqual(payload["missing"], ["AAPL"])

    def test_force_bypasses_fresh_cache_and_refetches_all_symbols(self):
        self.write_cache(stale=False)
        updated_payload = copy.deepcopy(PAYLOAD)
        updated_payload["chart"]["result"][0]["meta"]["regularMarketPrice"] = 222
        fetch = unittest.mock.Mock(
            side_effect=lambda query, symbol, name, prefix, now: stocks.parse_quote(
                updated_payload, symbol, name, prefix, now
            )
        )
        result = stocks.quotes(self.cache, fetch, force=True)
        self.assertEqual(fetch.call_count, len(stocks.QUOTES))
        self.assertTrue(all(quote["price"] == 222 for quote in result["quotes"]))
        self.assertEqual(json.loads(self.path.read_text()), result)

    def test_force_preserves_fresh_cache_when_all_fetches_fail(self):
        self.write_cache(stale=False)
        result = stocks.quotes(self.cache, self.fetch, force=True)
        self.assertEqual(self.fetch.call_count, len(stocks.QUOTES))
        self.assertEqual(result["quotes"], self.cached["quotes"])
        self.assertEqual(result["updated"], self.cached["updated"])
        self.assertIn("Could not refresh", result.get("error", ""))

    def test_main_force_failed_refresh_preserves_recent_cache_and_exits_nonzero(self):
        cache_dir = self.cache / "quickshell-stocks"
        cache_dir.mkdir()
        self.path = cache_dir / "quotes.json"
        self.write_cache(stale=False)
        stdout, stderr = io.StringIO(), io.StringIO()
        with (
            patch.dict(os.environ, {"XDG_CACHE_HOME": str(self.cache)}),
            patch.object(stocks, "fetch_quote", side_effect=OSError("offline")),
            contextlib.redirect_stdout(stdout),
            contextlib.redirect_stderr(stderr),
        ):
            code = stocks.main(["--force"])
        self.assertEqual(code, 1)
        self.assertIn("Could not refresh", stderr.getvalue())
        payload = json.loads(stdout.getvalue())
        self.assertEqual(payload["quotes"], self.cached["quotes"])
        self.assertEqual(payload["updated"], self.cached["updated"])
        self.assertEqual(payload["missing"], [])
        self.assertIn("Could not refresh", payload["error"])
        self.assertEqual(json.loads(self.path.read_text()), self.cached)

    def test_cache_refreshed_during_lock_acquisition_is_reused(self):
        lock = stocks.fcntl.flock

        def acquire(*args):
            lock(*args)
            self.write_cache(stale=False)

        with patch.object(stocks.fcntl, "flock", side_effect=acquire):
            self.assertEqual(
                stocks.quotes(self.cache, self.fetch)["updated"], self.cached["updated"]
            )
        self.fetch.assert_not_called()

    def test_failed_refresh_preserves_stale_cache(self):
        self.write_cache()
        self.assertEqual(stocks.quotes(self.cache, self.fetch)["updated"], self.cached["updated"])
        self.assertEqual(self.fetch.call_count, len(stocks.QUOTES))
        self.assertEqual(json.loads(self.path.read_text()), self.cached)

    def test_partial_failure_retains_previous_quotes_and_their_timestamps(self):
        self.write_cache()

        def fetch(query, symbol, name, prefix, now):
            if symbol == "MSFT":
                raise OSError("offline")
            return stocks.parse_quote(PAYLOAD, symbol, name, prefix, now)

        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            result = stocks.quotes(self.cache, fetch)
        self.assertIn("Failed to fetch quote for MSFT: offline", stderr.getvalue())
        self.assertEqual([q["symbol"] for q in result["quotes"]], [q[1] for q in stocks.QUOTES])
        self.assertEqual(result["quotes"][0], self.cached["quotes"][0])
        self.assertTrue(all(q["updated"] > 1 for q in result["quotes"][1:]))
        self.assertEqual(result["updated"], 1)
        self.assertIsNone(stocks.fresh_cache(self.path, time.time()))
        self.assertEqual(result.pop("failed"), ["MSFT"])
        self.assertEqual(result, json.loads(self.path.read_text()))
        self.assertEqual(list(self.cache.glob(".quotes-prices.*")), [])

    def test_truncated_http_response_only_affects_that_quote(self):
        self.write_cache()

        def fetch(query, symbol, name, prefix, now):
            if symbol == "MSFT":
                raise http.client.IncompleteRead(b"partial")
            return stocks.parse_quote(PAYLOAD, symbol, name, prefix, now)

        with contextlib.redirect_stderr(io.StringIO()):
            result = stocks.quotes(self.cache, fetch)
        self.assertEqual(result["failed"], ["MSFT"])
        self.assertEqual(result["quotes"][0], self.cached["quotes"][0])
        self.assertTrue(all(q["updated"] > 1 for q in result["quotes"][1:]))

    def test_forced_partial_refresh_reports_recent_fallback_without_caching_failure(self):
        cache_dir = self.cache / "quickshell-stocks"
        cache_dir.mkdir()
        self.path = cache_dir / "quotes.json"
        self.write_cache(stale=False)

        def fetch(query, symbol, name, prefix, now):
            if symbol == "MSFT":
                raise OSError("offline")
            return stocks.parse_quote(PAYLOAD, symbol, name, prefix, now)

        output = io.StringIO()
        with (
            patch.dict(os.environ, {"XDG_CACHE_HOME": str(self.cache)}),
            patch.object(stocks, "load_quotes", return_value=(stocks.QUOTES, "")),
            patch.object(stocks, "fetch_quote", side_effect=fetch),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            self.assertEqual(stocks.main(["--force"]), 1)
        result = json.loads(output.getvalue())
        self.assertEqual(result["failed"], ["MSFT"])
        self.assertEqual(result["missing"], [])
        self.assertEqual(result["quotes"][0], self.cached["quotes"][0])
        self.assertNotIn("failed", json.loads(self.path.read_text()))

    def test_parallel_fetches_are_bounded_and_preserve_order(self):
        barrier = threading.Barrier(stocks.FETCH_WORKERS)
        lock = threading.Lock()
        active = peak = 0

        def fetch(query, symbol, name, prefix, now):
            nonlocal active, peak
            with lock:
                active += 1
                peak = max(peak, active)
            try:
                if symbol in [q[1] for q in stocks.QUOTES[: stocks.FETCH_WORKERS]]:
                    barrier.wait(timeout=5)
                return stocks.parse_quote(PAYLOAD, symbol, name, prefix, now)
            finally:
                with lock:
                    active -= 1

        result = stocks.quotes(self.cache, fetch)
        self.assertEqual(peak, stocks.FETCH_WORKERS)
        self.assertEqual([q["symbol"] for q in result["quotes"]], [q[1] for q in stocks.QUOTES])

    def test_partial_cache_retries_only_stale_or_missing_quotes(self):
        self.write_cache(stale=False)
        fresh = copy.deepcopy(self.cached["quotes"][1:])
        self.cached["quotes"][0]["updated"] = 1
        self.cached["updated"] = 1
        self.path.write_text(json.dumps(self.cached))
        for missing in (False, True):
            with self.subTest(missing=missing):
                if missing:
                    self.path.write_text(json.dumps({**self.cached, "quotes": fresh}))
                self.fetch.reset_mock()
                result = stocks.quotes(self.cache, self.fetch)
                self.assertEqual(self.fetch.call_count, 1)
                self.assertEqual(self.fetch.call_args.args[1], stocks.QUOTES[0][1])
                self.assertEqual(result["quotes"][-len(fresh) :], fresh)

    def test_failed_repairs_keep_fresh_prices_without_rewriting_partial_cache(self):
        self.write_cache(stale=False)
        first, second, missing = stocks.QUOTES[:3]
        fresh, stale = self.cached["quotes"][:2]
        stale["updated"] = 1
        self.cached["quotes"] = [fresh, stale]
        self.cached["updated"] = 1
        self.write_cache()
        with contextlib.redirect_stderr(io.StringIO()) as errors:
            result = stocks.quotes(self.cache, self.fetch, configured=(second, missing, first))
        self.assertEqual(result, {"quotes": [stale, fresh], "updated": 1, "failed": [second[1]]})
        self.assertEqual(
            errors.getvalue().splitlines(),
            [f"Failed to fetch quote for {spec[1]}: offline" for spec in (second, missing)],
        )
        self.assertEqual(json.loads(self.path.read_text()), self.cached)

    def test_partial_cache_repair_preserves_fresh_quotes_and_becomes_fresh(self):
        self.write_cache(stale=False)
        fresh = copy.deepcopy(self.cached["quotes"][1:])
        self.cached["quotes"][0]["updated"] = 1
        self.path.write_text(json.dumps(self.cached))
        fetch = unittest.mock.Mock(
            side_effect=lambda query, symbol, name, prefix, now: stocks.parse_quote(
                PAYLOAD, symbol, name, prefix, now
            )
        )
        result = stocks.quotes(self.cache, fetch)
        self.assertEqual(fetch.call_count, 1)
        self.assertEqual(result["quotes"][1:], fresh)
        self.assertIsNotNone(stocks.fresh_cache(self.path, time.time()))
        self.assertEqual(stocks.quotes(self.cache, fetch)["quotes"], result["quotes"])
        self.assertEqual(fetch.call_count, 1)

    def test_cache_write_failure_returns_fetched_quotes_and_reports_storage_error(self):
        for previous in (False, True):
            with self.subTest(previous=previous):
                if previous:
                    self.write_cache()

                def fetch(query, symbol, name, prefix, now):
                    return stocks.parse_quote(PAYLOAD, symbol, name, prefix, now)

                with (
                    patch.object(stocks.os, "replace", side_effect=OSError("storage unavailable")),
                    patch("sys.stderr") as errors,
                ):
                    result = stocks.quotes(self.cache, fetch)
                self.assertEqual(len(result["quotes"]), len(stocks.QUOTES))
                self.assertTrue(all(q["updated"] > 1 for q in result["quotes"]))
                self.assertIn(
                    "Cannot save market cache",
                    "".join(c.args[0] for c in errors.write.call_args_list),
                )
                if previous:
                    self.assertEqual(json.loads(self.path.read_text()), self.cached)
                else:
                    self.assertFalse(self.path.exists())
                self.assertEqual(list(self.cache.glob(".quotes-prices.*")), [])

    def test_invalid_cached_quotes_are_filtered_and_trigger_refresh(self):
        self.write_cache(stale=False)
        good = self.cached["quotes"][0]
        for bad in (
            None,
            {},
            {**good, "price": float("nan")},
            {**good, "history": [float("inf")]},
            {**good, "updated": True},
            {**good, "name": 42},
        ):
            with self.subTest(bad=bad):
                self.path.write_text(json.dumps({**self.cached, "quotes": [good, bad]}))
                self.assertEqual(stocks.read_cache(self.path)["quotes"], [good])
                self.assertIsNone(stocks.fresh_cache(self.path, time.time()))
                json.dumps(stocks.read_cache(self.path), allow_nan=False)

    def test_failed_atomic_replace_preserves_previous_cache_and_cleans_temp(self):
        self.write_cache()
        with (
            patch.object(stocks.os, "replace", side_effect=OSError("write failed")),
            self.assertRaises(OSError),
        ):
            stocks.write_cache(self.path, {"quotes": []})
        self.assertEqual(json.loads(self.path.read_text()), self.cached)
        self.assertEqual(list(self.cache.glob(".quotes-prices.*")), [])

    def test_corrupt_or_incompatible_cache_is_ignored(self):
        for text in (
            "not json",
            "[]",
            '{"version":2}',
            '{"version":3,"quotes":[],"updated":"bad"}',
        ):
            self.path.write_text(text)
            self.assertEqual(stocks.quotes(self.cache, self.fetch), {"quotes": [], "updated": 0})

    def test_main_reports_missing_symbols_without_hiding_available_quotes(self):
        available, *missing = self.cached["quotes"]
        with (
            patch.object(stocks, "quotes", return_value={"quotes": [available], "updated": 1}),
            patch("builtins.print") as output,
        ):
            self.assertEqual(stocks.main(), 0)
        payload = json.loads(output.call_args.args[0])
        self.assertEqual(payload["quotes"], [available])
        self.assertEqual(payload["missing"], [quote["symbol"] for quote in missing])

    def test_main_reports_cache_failure_with_stale_payload(self):
        self.write_cache()
        with (
            patch.dict(os.environ, {"XDG_CACHE_HOME": str(self.cache.parent)}),
            patch.object(stocks, "quotes", side_effect=OSError("lock failed")),
            patch.object(stocks, "read_cache", return_value=self.cached),
            patch("builtins.print") as output,
        ):
            self.assertEqual(stocks.main(), 1)
        self.assertIn("Cannot refresh market cache", output.call_args_list[0].args[0])

    def test_main_uses_only_absolute_xdg_cache_directories(self):
        for base in ("", "relative/cache", str(self.cache / "absolute")):
            with (
                self.subTest(base=base),
                patch.dict(os.environ, {"XDG_CACHE_HOME": base}),
                patch.object(stocks.Path, "home", return_value=self.cache / "home"),
                patch.object(stocks, "quotes", return_value={"quotes": [], "updated": 0}) as fetch,
                patch("builtins.print"),
            ):
                self.assertEqual(stocks.main(), 0)
                expected = (
                    Path(base)
                    if base and Path(base).is_absolute()
                    else self.cache / "home" / ".cache"
                )
                fetch.assert_called_once_with(expected / "quickshell-stocks")

    def test_main_force_flag_passes_force_true(self):
        with (
            patch.dict(os.environ, {"XDG_CACHE_HOME": str(self.cache)}),
            patch.object(stocks, "quotes", return_value={"quotes": [], "updated": 0}) as fetch,
            patch("builtins.print"),
        ):
            self.assertEqual(stocks.main(["--force"]), 0)
            fetch.assert_called_once_with(self.cache / "quickshell-stocks", force=True)

    def test_load_quotes_reads_custom_config_and_validates_entries(self):
        config = self.cache / "stocks.json"
        self.assertEqual(stocks.load_quotes(config), (stocks.DEFAULT_QUOTES, ""))

        config.write_text(
            json.dumps(
                {
                    "quotes": [
                        {"query": "AAPL", "name": "Apple"},
                        {"query": "ETH-USD", "symbol": "ETH", "name": "Ethereum", "prefix": "$"},
                    ]
                }
            )
        )
        custom, warning = stocks.load_quotes(config)
        self.assertEqual(warning, "")
        self.assertEqual(
            custom, (("AAPL", "AAPL", "Apple", "$"), ("ETH-USD", "ETH", "Ethereum", "$"))
        )

        with (
            patch.dict(
                os.environ,
                {"DOTFILES_STOCKS_CONFIG": str(config), "XDG_CACHE_HOME": str(self.cache)},
            ),
            patch.object(stocks, "quotes", return_value={"quotes": [], "updated": 0}) as fetch,
            patch("builtins.print") as output,
        ):
            self.assertEqual(stocks.main(), 0)
        fetch.assert_called_once_with(self.cache / "quickshell-stocks", configured=custom)
        self.assertEqual(json.loads(output.call_args.args[0])["missing"], ["AAPL", "ETH"])

        for bad in (
            "not json",
            "[]",
            json.dumps([{"query": "../evil"}]),
            json.dumps([{"query": "AAPL"}, {"query": "AAPL"}]),
        ):
            with self.subTest(bad=bad):
                config.write_text(bad)
                stderr = io.StringIO()
                with contextlib.redirect_stderr(stderr):
                    configured, warning = stocks.load_quotes(config)
                self.assertEqual(configured, stocks.DEFAULT_QUOTES)
                self.assertIn("default watchlist", warning)
                self.assertIn("Ignoring invalid market config", stderr.getvalue())

    def test_main_reports_watchlist_fallback_until_config_is_fixed(self):
        config = self.cache / "stocks.json"

        def fetch(query, symbol, name, prefix, now):
            return stocks.parse_quote(PAYLOAD, symbol, name, prefix, now)

        with (
            patch.dict(
                os.environ,
                {"DOTFILES_STOCKS_CONFIG": str(config), "XDG_CACHE_HOME": str(self.cache)},
            ),
            patch.object(stocks, "fetch_quote", side_effect=fetch),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            for content in (None, "not json"):
                if content:
                    config.write_text(content)
                with contextlib.redirect_stdout(io.StringIO()) as output:
                    self.assertEqual(stocks.main(), 0)
                payload = json.loads(output.getvalue())
                self.assertIn("default watchlist", payload["configWarning"])
                self.assertEqual(payload["quotes"][0]["symbol"], stocks.DEFAULT_QUOTES[0][1])
            config.write_text('[{"query":"AAPL"}]')
            with contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(stocks.main(), 0)
            payload = json.loads(output.getvalue())
            self.assertNotIn("configWarning", payload)
            self.assertEqual(payload["quotes"][0]["symbol"], "AAPL")

    def test_concurrent_subprocesses_single_refresh_ignores_legacy_lock_dirs(self):
        with tempfile.TemporaryDirectory() as root_str:
            root = Path(root_str)
            site_dir = root / "site"
            cache_dir = root / "home" / ".cache" / "quickshell-stocks"
            (cache_dir / "quotes-prices.lock").mkdir(parents=True)
            (cache_dir / "quotes-prices.lock.reap").mkdir(parents=True)
            site_dir.mkdir(parents=True)
            # Orphaned directories from the old protocol must not block the kernel lock.
            (cache_dir / "quotes-prices.lock" / "pid").write_text("99999999\n", encoding="utf-8")

            fetch_calls = root / "fetch-calls"
            (site_dir / "sitecustomize.py").write_text(
                "import pathlib, time, urllib.error, urllib.request\n"
                f"ROOT = pathlib.Path({str(root)!r})\n"
                f"CALLS = pathlib.Path({str(fetch_calls)!r})\n"
                "def fake_urlopen(request, timeout=None):\n"
                "    with CALLS.open('ab') as handle:\n"
                "        handle.write(b'x')\n"
                "    for _ in range(100):\n"
                "        completed = sum(1 for p in ROOT.glob('result-*') if p.stat().st_size > 0)\n"
                "        if completed >= 19:\n"
                "            raise urllib.error.URLError('offline')\n"
                "        time.sleep(0.05)\n"
                "    raise urllib.error.URLError('timeout')\n"
                "urllib.request.urlopen = fake_urlopen\n",
                encoding="utf-8",
            )

            env = os.environ.copy()
            env["PYTHONPATH"] = str(site_dir)
            env["HOME"] = str(root / "home")
            env["XDG_CACHE_HOME"] = str(root / "home" / ".cache")
            env.pop("DOTFILES_STOCKS_CONFIG", None)

            procs = []
            handles = []
            try:
                for i in range(20):
                    handle = (root / f"result-{i}").open("wb")
                    handles.append(handle)
                    procs.append(
                        subprocess.Popen(
                            [sys.executable, str(SCRIPT)],
                            env=env,
                            stdout=handle,
                            stderr=subprocess.DEVNULL,
                        )
                    )
                for proc in procs:
                    proc.wait(timeout=30)
            finally:
                for handle in handles:
                    handle.close()

            calls = len(fetch_calls.read_bytes()) if fetch_calls.exists() else 0
            expected_calls = len(stocks.QUOTES)
            self.assertEqual(
                calls,
                expected_calls,
                f"expected one stock refresh ({expected_calls} calls), observed {calls}",
            )

    def test_subprocess_end_to_end_json_schema(self):
        sample_chart = json.dumps(PAYLOAD)
        with tempfile.TemporaryDirectory() as root_str:
            root = Path(root_str)
            site_dir = root / "site"
            site_dir.mkdir(parents=True)
            (site_dir / "sitecustomize.py").write_text(
                "import urllib.request\n"
                f"BODY = {sample_chart.encode('utf-8')!r}\n"
                "class FakeResponse:\n"
                "    def __enter__(self): return self\n"
                "    def __exit__(self, *args): return False\n"
                "    def read(self, size=-1): return BODY[:size] if size >= 0 else BODY\n"
                "urllib.request.urlopen = lambda request, timeout=None: FakeResponse()\n",
                encoding="utf-8",
            )

            env = os.environ.copy()
            env["PYTHONPATH"] = str(site_dir)
            env["HOME"] = str(root / "home")
            env["XDG_CONFIG_HOME"] = str(root / "home" / ".config")
            env["XDG_CACHE_HOME"] = str(root / "home" / ".cache")
            env.pop("DOTFILES_STOCKS_CONFIG", None)

            result = subprocess.run(
                [sys.executable, str(SCRIPT)],
                env=env,
                text=True,
                capture_output=True,
                check=False,
                timeout=30,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            payload = json.loads(result.stdout)
            self.assertEqual(payload["version"], stocks.CACHE_VERSION)
            self.assertGreater(payload["updated"], 0)
            self.assertEqual(len(payload["quotes"]), len(stocks.DEFAULT_QUOTES))
            for quote, (query, _, _, _) in zip(
                payload["quotes"], stocks.DEFAULT_QUOTES, strict=True
            ):
                self.assertEqual(quote["query"], query)
                self.assertGreater(quote["updated"], 0)
                self.assertEqual(quote["price"], 110)
                self.assertEqual(quote["name"], "Test Instrument")
                self.assertEqual(quote["change"], 5.5)
                self.assertEqual(quote["history"], [80, 100, 110])
                self.assertEqual(quote["historyStart"], 1000)
                self.assertEqual(quote["yearChange"], 37.5)
                self.assertEqual(quote["yearLow"], 70)
                self.assertEqual(quote["yearHigh"], 120)


if __name__ == "__main__":
    unittest.main()
