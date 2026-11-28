{
  description = "The Messenger Nexus research prototype: the Communication Nexus held as an organism.";

  inputs.base.url = "github:LiGoldragon/build-base";

  # Cargo.nix is generated from Cargo.lock by the build base's crate2nix and
  # committed:
  #   nix run github:LiGoldragon/build-base#crate2nix -- generate
  # The contract, messenger-core, is taken by git from research/d69736, where
  # its generated code is checked.
  outputs = { self, base }:
    base.lib.workspaceOutputs {
      cargoNix = ./Cargo.nix;
      # The communication tests require its trace feature.
      memberChecks = { check, ... }: {
        communication = check "communication" [ "trace" ];
      };
    };
}
