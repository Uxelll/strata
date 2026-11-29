# StrataOS Modular Architecture Aggregator.
{ ... }:

{
  imports = [
    ./options.nix
    ./origin.nix
    ./core.nix
    ./storage.nix
    ./stateless.nix
    ./performance.nix
    ./hardware.nix
    ./network.nix
    ./security.nix
    ./cache.nix
    ./design-system.nix
    ./desktop.nix
    ./recovery.nix
    ./intelligence.nix
    ./orchestration.nix
    ./resilience.nix
    ./app.nix
  ];
}
