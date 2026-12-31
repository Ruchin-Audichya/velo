{
  description = "Velo, a fast native WhatsApp client for the desktop";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      forEachSystem = nixpkgs.lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
      ];
    in
    {
      packages = forEachSystem (system: rec {
        velo = nixpkgs.legacyPackages.${system}.callPackage ./packaging/linux/nix/package.nix { };
        default = velo;
      });
    };
}
