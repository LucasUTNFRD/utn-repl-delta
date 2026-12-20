{ pkgs, system }:

let
  python = pkgs.python313;
  isolate = pkgs.isolate;
  baseline = pkgs.coreutils;
  pythonClosure = pkgs.closureInfo { rootPaths = [ python ]; };
  baselineClosure = pkgs.closureInfo { rootPaths = [ baseline ]; };
  config = pkgs.writeText "repldelta-isolate.cf" ''
    box_root=/run/repldelta-python-pilot/boxes
    lock_root=/run/repldelta-python-pilot/isolate-locks
    cg_root=auto:/run/repldelta-python-pilot/cgroup
    first_uid=60000
    first_gid=60000
    num_boxes=1
    restricted_init=1
  '';
  manifest = pkgs.writeText "repldelta-python-profile.json" (
    builtins.toJSON {
      id = "python313-isolate-v1";
      inherit system;
      nixVersion = "2.34.4";
      pythonVersion = python.version;
      isolateVersion = isolate.version;
      isolateExecutable = "${isolate}/bin/isolate";
      isolateConfig = "${config}";
      boxRoot = "/run/repldelta-python-pilot/boxes";
      boxId = 0;
      cgroupRootFile = "/run/repldelta-python-pilot/cgroup";
      command = [
        "${python}/bin/python3"
        "-I"
        "-B"
        "-X"
        "utf8"
        "/box/main.py"
      ];
      baselineCommand = [ "${baseline}/bin/true" ];
      environment = {
        LC_ALL = "C";
        TZ = "UTC";
      };
      limits = {
        cpuSeconds = "0.5";
        wallSeconds = "2";
        memoryKiB = 131072;
        processes = 1;
        openFiles = 32;
        fileKiB = 64;
        streamBytes = 65536;
        scratchBytes = 0;
      };
    }
  );
in
pkgs.runCommand "repldelta-python-profile" { nativeBuildInputs = [ pkgs.makeWrapper ]; } ''
  install -Dm444 ${manifest} "$out/share/repldelta-python/profile.json"
  install -Dm444 ${pythonClosure}/store-paths "$out/share/repldelta-python/python-closure"
  install -Dm444 ${baselineClosure}/store-paths "$out/share/repldelta-python/baseline-closure"
  install -Dm444 ${./pilot.py} "$out/share/repldelta-python/pilot.py"
  mkdir -p "$out/share/repldelta-python/fixtures"
  cp ${../fixtures/python}/* "$out/share/repldelta-python/fixtures/"
  makeWrapper ${python}/bin/python3 "$out/bin/repldelta-python-pilot" \
    --add-flags "-I -B $out/share/repldelta-python/pilot.py"
  makeWrapper ${isolate}/bin/isolate-cg-keeper "$out/bin/repldelta-isolate-cg-keeper" \
    --set ISOLATE_CONFIG_FILE ${config}
''
