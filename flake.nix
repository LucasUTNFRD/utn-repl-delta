{
  description = "Offline Python fixture profile for REPL-Delta";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs = { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; };
      pythonProfile = import ./nix/python-profile.nix { inherit pkgs system; };
    in
    {
      packages.${system}.python-profile = pythonProfile;
      checks.${system}.python-profile = pkgs.runCommand "repldelta-python-profile-check" { } ''
        ${pkgs.python313}/bin/python3 -I -B ${./nix/test_pilot.py} ${pythonProfile}
        touch "$out"
      '';
    };
}
