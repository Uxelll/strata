# Data only. Never import or execute code from the upstream catalog.
{ pkgs }:
let
  rev = "df1a03d7d838026f3c70ca18b1d8867f605ed51c";
  fetch = section: file: hash: pkgs.fetchurl {
    url = "https://raw.githubusercontent.com/snowfallorg/nixos-appstream-data/${rev}/appstream/nixos-unstable${section}/${file}";
    inherit hash;
  };
  xml = "Components-x86_64-linux.xml.gz";
  icons = "icons-64x64.tar.gz";
in
pkgs.runCommand "strata-appstream-${builtins.substring 0 8 rev}" { } ''
  ${pkgs.python3}/bin/python ${./appstream.py} "$out" \
    ${fetch "" xml "sha256-1Unl2vWszlUVbzJReh24cfMuhpHtVAXtJVUsWbreZ6Q="} \
    ${fetch "" icons "sha256-cIU6P1XzJHIFNvx14DnsVD0RDR7EhD0vowXwjRFg6BA="} \
    ${fetch "-unfree" xml "sha256-R7mw2SOjd6bQRcrorBXui4OsYXTSWH+cjHlr/5g1pHo="} \
    ${fetch "-unfree" icons "sha256-LEvev8ASAyQxepmoKIs3MfNKL+7d5E6gu98CX9wtBrQ="}
''
