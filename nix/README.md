# Python profile pilot

The x86-64 Linux flake packages CPython 3.13 and Isolate from one locked Nixpkgs revision. The pilot accepts a single built-in fixture suite and a cleanup command. It reserves Isolate box 0 and UID and GID 60000 on a dedicated fixture host. Reserve these numeric IDs for Isolate and keep the pilot separate from any other Isolate instance using them.

With Nix 2.34.4 on a build machine:

```sh
nix --extra-experimental-features 'nix-command flakes' flake check --no-write-lock-file
nix --extra-experimental-features 'nix-command flakes' build --no-write-lock-file .#python-profile
profile=$(readlink -f result)
nix --extra-experimental-features 'nix-command flakes' path-info --recursive --json "$profile"
```

Transfer the full profile closure with `nix copy` before disconnecting the fixture host. Retain the store path and closure report with any measurement. Use `nix store verify --recursive --no-trust "$profile"` to check local contents against the registered hashes before running. The locked manifest is `share/repldelta-python/profile.json` inside the package. The adjacent closure lists specify the only Nix store directories mounted inside the box.

Run on a dedicated x86-64 Linux fixture VM with systemd, cgroup v2 delegation and working Isolate namespaces. The kernel must expose `memory.peak` and `cgroup.kill`. With the verified profile store path available in `$profile`:

```sh
sudo systemd-run --unit=repldelta-isolate-pilot --property=Delegate=yes \
  --property=Type=notify "$profile/bin/repldelta-isolate-cg-keeper"
sudo "$profile/bin/repldelta-python-pilot"
sudo systemctl stop repldelta-isolate-pilot
```

Isolate starts a fresh box for each run, with its own network namespace, read-only source and toolchain directories, and no writable scratch mount. The controller provides stdin and captures stdout and stderr in separate, size-limited files outside the box. Reaching 64 KiB on either stream counts as an output limit. The expected output stays in the controller. Do not place submissions in the bundled fixtures.

The pilot reports end-to-end time for the first run, nearest-rank warm p95 over 20 runs, and peak cgroup memory for an empty `true` command and a trivial Python case. For a cold host-start measurement, reboot the fixture VM before starting the service and record the host state alongside the report. The pilot requires correct output and separate timeout, output-limit and program-error outcomes. It exits with status 2 when the fixture criteria, sandbox setup, accounting or cleanup fail. Review the kernel journal for host OOM kills during the run and reject any affected measurements.

Each run checks that its cgroup is empty and confirms removal of the cgroup, box and controller staging directory before reporting an outcome. If the controller was interrupted, run `sudo "$profile/bin/repldelta-python-pilot" --cleanup` while the keeper is still running. The cleanup command operates on the dedicated Isolate slot. A killed controller can also leave a private `fixture-*` staging directory under `/run/repldelta-python-pilot`; remove it after confirming the controller has exited.
