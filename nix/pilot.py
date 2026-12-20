"""Exercise the packaged Isolate profile using fixed local fixtures."""

import fcntl
import json
import math
import os
from pathlib import Path, PurePosixPath
import signal
import stat
import subprocess
import sys
import tempfile
import time

PACKAGE = Path(__file__).resolve().parent
CONTROLLER_TIMEOUT = 12


class InfrastructureFailure(Exception):
    pass


def require(condition, message):
    if not condition:
        raise InfrastructureFailure(message)


def read_pairs(contents, separator):
    return dict(line.split(separator, 1) for line in contents.splitlines())


def interpret(returncode, metadata, stream_sizes, limit, events):
    status = metadata.get("status")
    require(
        (returncode == 0 and status is None and metadata.get("exitcode") == "0")
        or (returncode == 1 and status in {"RE", "SG", "TO"}),
        metadata.get("message", "Isolate failed to report a program outcome"),
    )
    require(metadata.get("exitcode") != "127", "Sandbox command could not execute")
    cpu = float(metadata["time"])
    wall = float(metadata["time-wall"])
    memory = int(metadata["cg-mem"])
    require(
        all(math.isfinite(value) and value >= 0 for value in (cpu, wall))
        and memory > 0,
        "Isolate returned invalid accounting",
    )

    if int(events["oom_kill"]):
        require(int(events["oom"]), "OOM kill outside the box memory limit")
        verdict = "memory-limit"
    elif status == "TO":
        verdict = "timeout"
    elif str(signal.SIGXFSZ.value) == metadata.get("exitsig") or limit in stream_sizes:
        verdict = "output-limit"
    elif returncode:
        verdict = "program-error"
    else:
        verdict = "ok"

    return {"verdict": verdict, "cpu_s": cpu, "wall_s": wall, "peak_kib": memory}


def invoke(profile, *args, **kwargs):
    command = [profile["isolateExecutable"], "--cg", f'--box-id={profile["boxId"]}']
    return subprocess.run(
        [*command, *args],
        env={"ISOLATE_CONFIG_FILE": profile["isolateConfig"]},
        timeout=CONTROLLER_TIMEOUT,
        **kwargs,
    )


def checked_invoke(profile, *args):
    result = invoke(
        profile, *args, stdin=subprocess.DEVNULL, capture_output=True, text=True
    )
    require(result.returncode == 0, result.stderr.strip() or f"Isolate failed: {args[0]}")
    return result.stdout.strip()


def read_closure(name):
    mounts = []
    for entry in (PACKAGE / name).read_text().splitlines():
        path = PurePosixPath(entry)
        require(
            path.parent == PurePosixPath("/nix/store") and Path(entry).is_dir(),
            f"Missing or invalid closure directory: {entry}",
        )
        mounts.append(f"--dir={entry}={entry}:norec")
    require(bool(mounts), "Toolchain closure is empty")
    return mounts


def run_fixture(profile, fixture, mounts, box_path, cgroup_path):
    limits = profile["limits"]
    require(limits["scratchBytes"] == 0, "This profile requires read-only scratch")
    require(
        limits["streamBytes"] == limits["fileKiB"] * 1024,
        "Stream limit must match the file size limit",
    )
    fixtures = PACKAGE / "fixtures"
    baseline = fixture is None
    command = profile["baselineCommand"] if baseline else profile["command"]
    working_root = Path(profile["boxRoot"]).parent
    started = time.monotonic()

    with tempfile.TemporaryDirectory(prefix="fixture-", dir=working_root) as temporary:
        temporary = Path(temporary)
        source = temporary / "source"
        source.mkdir()
        source.chmod(0o755)
        if not baseline:
            (source / "main.py").write_bytes((fixtures / f"{fixture}.py").read_bytes())
            (source / "main.py").chmod(0o444)
        stdin = temporary / "stdin"
        stdin.write_bytes((fixtures / "correct.in").read_bytes() if fixture == "correct" else b"")
        stdout = temporary / "stdout"
        stderr = temporary / "stderr"
        meta = temporary / "meta"

        require(not box_path.exists() and not cgroup_path.exists(), "Isolate slot needs cleanup")
        try:
            box = checked_invoke(profile, "--init")
            require(Path(box) == box_path and cgroup_path.is_dir(), "Unexpected Isolate slot paths")
            for name in ("cpu.stat", "memory.max", "memory.peak", "memory.events", "cgroup.kill"):
                require((cgroup_path / name).is_file(), f"Missing cgroup feature: {name}")
            with (
                stdin.open("rb") as input_file,
                stdout.open("wb") as output_file,
                stderr.open("wb") as error_file,
            ):
                result = invoke(
                    profile,
                    "--silent",
                    "--no-default-dirs",
                    f"--dir=box={source}:noexec:norec",
                    *mounts,
                    *(f"--env={key}={value}" for key, value in profile["environment"].items()),
                    f'--time={limits["cpuSeconds"]}',
                    f'--wall-time={limits["wallSeconds"]}',
                    f'--cg-mem={limits["memoryKiB"]}',
                    f'--processes={limits["processes"]}',
                    f'--open-files={limits["openFiles"]}',
                    f'--fsize={limits["fileKiB"]}',
                    "--core=0",
                    f"--meta={meta}",
                    "--run",
                    "--",
                    *command,
                    stdin=input_file,
                    stdout=output_file,
                    stderr=error_file,
                )

            require(
                read_pairs((cgroup_path / "cgroup.events").read_text(), " ")["populated"] == "0",
                "Processes remain in the sandbox cgroup",
            )
            events = read_pairs((cgroup_path / "memory.events").read_text(), " ")
            sizes = (stdout.stat().st_size, stderr.stat().st_size)
            limit = limits["streamBytes"]
            require(max(sizes) <= limit, "Isolate stream exceeded the file size limit")
            metadata = read_pairs(meta.read_text(), ":")
            record = interpret(result.returncode, metadata, sizes, limit, events)
            if fixture == "correct":
                require(
                    stdout.read_bytes() == (fixtures / "correct.out").read_bytes(),
                    "Fixture output mismatch",
                )
        finally:
            checked_invoke(profile, "--cleanup")
            require(not box_path.exists() and not cgroup_path.exists(), "Isolate cleanup left state behind")

    require(not temporary.exists(), "Pilot cleanup left staging files behind")
    return {**record, "elapsed_s": time.monotonic() - started}


def pilot(profile, operation):
    require(os.geteuid() == 0, "Dedicated Linux pilot requires a root controller")
    path = Path(profile["cgroupRootFile"]).parent
    path.mkdir(mode=0o755, exist_ok=True)
    attributes = path.lstat()
    require(
        attributes.st_uid == 0 and stat.S_ISDIR(attributes.st_mode)
        and not attributes.st_mode & 0o022,
        "Unsafe Isolate pilot directory",
    )

    with (path / "pilot.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        cgroup_root = Path(checked_invoke(profile, "--print-cg-root")).resolve(strict=True)
        require(cgroup_root.is_relative_to("/sys/fs/cgroup"), "Expected a cgroup v2 hierarchy")
        require(
            {"cpuset", "memory"} <= set((cgroup_root / "cgroup.subtree_control").read_text().split()),
            "Isolate requires delegated CPU-set and memory controllers",
        )
        box_id = profile["boxId"]
        box_path = Path(profile["boxRoot"]) / str(box_id)
        cgroup_path = cgroup_root / f"box-{box_id}"
        if operation == "--cleanup":
            checked_invoke(profile, "--cleanup")
            require(not box_path.exists() and not cgroup_path.exists(), "Isolate cleanup left state behind")
            return

        python = read_closure("python-closure")
        baseline = read_closure("baseline-closure")
        print(json.dumps({
            "profile": profile["id"],
            "python": profile["pythonVersion"],
            "isolate": profile["isolateVersion"],
        }), flush=True)
        for name, fixture, mounts in (("empty", None, baseline), ("python", "correct", python)):
            cold = run_fixture(profile, fixture, mounts, box_path, cgroup_path)
            warm = [run_fixture(profile, fixture, mounts, box_path, cgroup_path) for _ in range(20)]
            samples = sorted(record["elapsed_s"] for record in warm)
            p95 = samples[math.ceil(0.95 * len(samples)) - 1]
            print(json.dumps({
                "case": name,
                "first_elapsed_s": cold["elapsed_s"],
                "warm_p95_s": p95,
                "peak_kib": max(record["peak_kib"] for record in [cold, *warm]),
            }), flush=True)
            require(all(record["verdict"] == "ok" for record in [cold, *warm]), f"{name} fixture failed")
            require(p95 <= 3, f"{name} warm p95 exceeded 3 seconds")
        for name, expected in (
            ("timeout", "timeout"),
            ("output", "output-limit"),
            ("runtime-error", "program-error"),
        ):
            result = run_fixture(profile, name, python, box_path, cgroup_path)
            print(json.dumps({"case": name, **result}), flush=True)
            require(result["verdict"] == expected, f"{name} fixture should produce {expected}")


def main():
    if sys.argv[1:] not in ([], ["--cleanup"]):
        print("usage: repldelta-python-pilot [--cleanup]", file=sys.stderr)
        return 2
    try:
        profile = json.loads((PACKAGE / "profile.json").read_text())
        pilot(profile, sys.argv[1] if len(sys.argv) > 1 else None)
    except (InfrastructureFailure, OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        print(f"pilot failure: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
