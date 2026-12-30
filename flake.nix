{
  description = "Read-only Git credential helper backed by SOPS-nix runtime secrets";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
    in
    {
      packages.${system}.default = pkgs.rustPlatform.buildRustPackage {
        pname = "git-credential-sops";
        version = "0.6.0";
        src = ./.;
        cargoLock.lockFile = ./Cargo.lock;

        meta = {
          description = "Read-only Git credential helper backed by SOPS-nix runtime secrets";
          license = pkgs.lib.licenses.gpl3Only;
          mainProgram = "git-credential-sops";
          platforms = [ system ];
        };
      };
    };
}
