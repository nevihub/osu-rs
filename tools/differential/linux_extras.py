"""Exercise the opt-in Linux tests with a private library snapshot and fake audio."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
# Select explicitly. In particular, never enable a newly ignored test that opens
# a window, uses an audio device or depends on a specific player's settings.
CHECKS = {
    "osu-app": ["firstrun::tests::offline_fails_with_advice_and_a_retry_with_a_connection_finishes",
                "lazer_db::tests::the_database_index_equals_the_oracle_index",
                "lazer_db::tests::the_database_offsets_equal_the_oracle_offsets",
                "play::tests::seek_reset_cost_scales_with_touched_objects"],
    "osu-app::it": ["stable_scores::listing_2000_stable_replays_cost"],
    "osu-audio": ["stream::tests::" + name for name in (
        "measure_first_decode_window_stop", "memory_probe_phases", "real_songs_stream_bit_for_bit",
        "real_songs_window_bit_for_bit_and_seek_gap")],
    "osu-lazer": ["song_select::carousel::tests::measure_apply_star_ratings_title_82k_batches_of_256",
                  "song_select::filter::tests::measure_index_bytes"],
    "osu-lazer::it": ["skin_sweep::render"],
    "osu-library": ["import::tests::measure_imported_scan_cold_and_warm"] + [
        "lazer_data::tests::" + name for name in (
            "a_damaged_database_does_not_panic", "matches_the_oracle_index_field_by_field",
            "mod_presets_of_the_real_database_read", "offsets_match_the_oracle_offsets_field_by_field",
            "skins_match_the_oracle_skin_index_field_by_field")],
    "osu-library::library": ["open_lazer_data_reads_the_real_database", "real_index",
                             "realm_cache_rebuilds_when_the_realm_changes"],
    "osu-skin::lazer_resources_real": ["extraction_matches_the_dev_assets_byte_for_byte"],
    "osu-skin::nuget_real": ["extraction_from_the_packages_equals_extraction_from_their_dlls"],
}


def setup(tmp, args):
    data = tmp / "osu"
    data.mkdir()
    for name in ("client.realm", "game.ini", "framework.ini"):
        shutil.copyfile(args.data / name, data / name)
    (data / "files").symlink_to((args.data / "files").resolve(), target_is_directory=True)
    library = tmp / "reference/library"
    library.mkdir(parents=True)
    for command, filename in (("library-index", "index"), ("skin-index", "skins"), ("offsets", "offsets")):
        subprocess.run([args.oracle, command, "--data", data, "-o", library / f"{filename}.json"],
                       check=True, cwd=tmp, stdout=subprocess.DEVNULL)
    tracks = ROOT / "reference/maps/audio-samples"
    (tmp / "tracks").write_text(f"{tracks}/sample.mp3\n{tracks}/sample.ogg\n")
    for package in ("osu-app", "osu-library"):
        (tmp / "crates" / package).mkdir(parents=True)
    cache = tmp / ".tools/dotnet-home/.nuget"
    cache.mkdir(parents=True)
    (cache / "packages").symlink_to(args.packages.resolve(), target_is_directory=True)
    return dict(os.environ, OSU_RS_ALLOW_SKIP="0", XDG_DATA_HOME=str(tmp), OSU_REALM_ORACLE_DATA=str(data),
                OSU_REALM_ORACLE_INDEX=str(library / "index.json"), OSU_REALM_ORACLE_SKINS=str(library / "skins.json"),
                OSU_REALM_ORACLE_OFFSETS=str(library / "offsets.json"), OSU_RS_NUGET_CACHE=str(args.packages.resolve()),
                OSU_RS_LAZER_DIR=str(args.oracle.parent), OSU_STREAM_LIST=str(tmp / "tracks"),
                OSU_MEASURE_TRACK=str(tracks / "sample.mp3"), SKIN_SWEEP_MAP="linear",
                SKIN_SWEEP_SKIN=str(ROOT / ".assets/test-skins/anim-judgements"),
                SKIN_SWEEP_DUMP=str(ROOT / "reference/golden/ui/legacy-user-skin-anim/judgement.json"),
                SKIN_SWEEP_OUT=str(tmp / "skin-output"))


def run(suite, name, tmp, env):
    manifest = Path(suite["cwd"])
    if name == "real_index" or name.startswith("firstrun::"):
        manifest = tmp / "crates" / manifest.name
    cmd = [suite["binary-path"], "--exact", "--ignored", name, "--nocapture"]
    with (tmp / "output").open("w+") as log:
        with subprocess.Popen(cmd, env=dict(env, CARGO_MANIFEST_DIR=str(manifest)), cwd=suite["cwd"],
                              stdout=log, stderr=subprocess.STDOUT) as proc:
            if name.endswith("memory_probe_phases"):
                samples = []
                while proc.poll() is None:
                    try:
                        lines = Path(f"/proc/{proc.pid}/smaps_rollup").read_text().splitlines()
                    except ProcessLookupError:
                        break
                    except FileNotFoundError:
                        break
                    samples.append(sum(int(line.split()[1]) for line in lines
                                       if line.startswith(("Private_Clean:", "Private_Dirty:"))))
                    time.sleep(0.5)
                if not samples:
                    raise RuntimeError("no private memory samples")
                print("Peak sampled private memory (KiB)", max(samples))
            proc.wait()
        log.seek(0)
        output = log.read()
    return proc.returncode == 0 and "1 passed" in output and "SKIPPED:" not in output


def main():
    if sys.platform != "linux":
        raise SystemExit("requires a Linux worker")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("oracle", type=Path)
    parser.add_argument("data", type=Path, help="lazer folder with client.realm, ini files and files/")
    parser.add_argument("--packages", type=Path, default=Path.home() / ".nuget/packages")
    args = parser.parse_args()
    args.oracle = args.oracle.resolve()
    cmd = ["cargo", "nextest", "list", "--locked", "--cargo-profile", "fasttest",
           "--run-ignored", "ignored-only", "--message-format", "json"]
    for package in sorted({k.split("::")[0] for k in CHECKS}):
        cmd.extend(["-p", package])
    suites = json.loads(subprocess.check_output(cmd, cwd=ROOT))["rust-suites"]
    failures = []
    with tempfile.TemporaryDirectory(prefix="osu-linux-checks-") as folder:
        tmp = Path(folder)
        env = setup(tmp, args)
        for key, names in CHECKS.items():
            for name in names:
                ok = run(suites[key], name, tmp, env)
                print("PASS" if ok else "FAIL", name, flush=True)
                if not ok:
                    failures.append(name)
    if failures:
        raise SystemExit("Failed: " + ", ".join(failures))


if __name__ == "__main__":
    main()
