{ lib, sources, declaration, lock }:
let
  specs = declaration.inputs or { };
  entries = removeAttrs lock [ "$declared" ];
  names = builtins.attrNames sources;
  validate = name: source:
    let
      spec = specs.${name};
      pin = entries.${name};
      matches = pattern: value: builtins.isString value && builtins.match pattern value != null;
      submodules = entry: (entry.submodules or false) == source.submodules;
    in
    assert lib.assertMsg (
      builtins.isAttrs spec && builtins.isAttrs pin
      && removeAttrs spec [ "type" "url" "submodules" ] == { }
      && removeAttrs pin [ "type" "url" "rev" "ref" "narHash" "lastModified" "submodules" ] == { }
      && (spec.type or null) == "fetch" && (pin.type or null) == "git"
      && matches "[0-9a-f]{40}" (pin.rev or null)
      && (pin.url or null) == source.url
      && (spec.url or null) == "git+${source.url}?rev=${pin.rev}"
      && submodules spec && submodules pin
      && (pin.ref or "HEAD") == "HEAD"
      && builtins.isInt (pin.lastModified or 0) && (pin.lastModified or 0) >= 0
      && matches "sha256-[A-Za-z0-9+/]{42}[AEIMQUYcgkosw048]=" (pin.narHash or null)
    ) "Invalid Tack source or mismatched spec and lock for '${name}'";
    pin;
  pins = builtins.mapAttrs validate sources;
in
assert lib.assertMsg (
  builtins.attrNames declaration == [ "inputs" ]
  && builtins.isAttrs specs && builtins.isAttrs lock
  && builtins.attrNames specs == names && builtins.attrNames entries == names
) "Tack specs and lock must match the reviewed sources";
assert lib.assertMsg (
  !(lock ? "$declared") || lock."$declared" == builtins.mapAttrs (_: spec: spec.url or null) specs
) "Tack declared URLs must match pins.toml";
builtins.deepSeq pins pins
