{ lib, root ? ../. }:
let
  sources = builtins.fromJSON (builtins.readFile ./tack-sources.json);
  declaration = builtins.fromTOML (builtins.readFile (root + "/.tack/pins.toml"));
  lock = builtins.fromJSON (builtins.readFile (root + "/.tack/pins.lock.json"));
  validatedPins =
    assert lib.assertMsg (builtins.attrNames recipes == builtins.attrNames sources)
      "Each reviewed Tack source requires a matching override recipe";
    import ./validate-tack.nix { inherit lib sources declaration lock; };

  versionFor = name: pin:
    sources.${name}.versions.${pin.rev} or "unstable-${builtins.substring 0 7 pin.rev}";

  direct = [
    "bash-git-prompt" "bash-preexec" "bat" "bcal" "bemenu" "bmon" "bottom" "brightnessctl"
    "btop" "catimg" "cava" "chafa" "choose" "cliphist" "clipmenu" "clipnotify" "cloc" "cmatrix"
    "cmus" "codespell" "colordiff" "cowsay" "cpufetch" "csvlens" "csvtk" "curlie" "dasel"
    "delta" "diffr" "difftastic" "direnv" "distrobox" "doggo" "dragon-drop" "duc" "duf"
    "duff" "dunst" "exif" "eza" "fasd" "fastfetch-unwrapped" "fastmod" "fclones" "fd"
    "fdupes" "feh" "fend" "fff" "ffmpegthumbnailer" "fx" "fzf" "fzf-git-sh" "fzy"
    "gdu" "ghq" "git-absorb" "git-extras" "git-imerge" "git-open" "git-quick-stats"
    "git-recent" "git-standup" "glances" "glmark2" "glow" "gotop" "gping" "grex" "grimblast"
    "gron" "gum" "hck" "hexyl" "htop" "httpie" "httpstat" "hwatch" "hyperfine" "hyprpicker"
    "hyprshot" "hyprsunset" "i3blocks" "icdiff" "inotify-tools" "iotop-c" "jless" "jo" "jp"
    "jp2a" "jpegoptim" "jq-lsp" "jqp" "jshon" "lazydocker" "lazygit" "lazyjournal" "lf" "lsd"
    "macchina" "maim" "mako" "mcfly" "micro" "miller" "mpc" "mpd-mpris" "mpvpaper" "multitail"
    "nnn" "notify-desktop" "numbat" "onefetch" "ouch" "oxipng" "pamixer" "pastel" "peco"
    "pfetch" "pipes" "playerctl" "powerline-go" "prettyping" "procs" "progress" "pulsemixer"
    "pure-prompt" "radeontop" "ranger" "ripgrep" "ripgrep-all" "rofi-calc" "rofi-emoji"
    "rofi-power-menu" "s-tui" "scc" "screenfetch" "scrot" "sd" "shellharden" "shfmt" "sift"
    "skim" "sl" "slop" "slurp" "superfile" "swappy" "swaybg" "swayidle" "swayimg" "sxhkd"
    "sxiv" "tealdeer" "termdown" "termshot" "tig" "timg" "tldr" "tmux" "tmux-mem-cpu-load"
    "tofi" "tokei" "trash-cli" "tre-command" "tty-clock" "unclutter-xfixes" "viddy" "vis" "viu"
    "vivid" "vkbasalt" "vkmark" "watchexec" "wayfreeze" "wayshot" "wf-recorder" "wl-clipboard"
    "wl-clipboard-rs" "wl-color-picker" "wl-mirror" "wlogout" "wofi-emoji" "wshowkeys" "wtype"
    "xbanish" "xclip" "xcolor" "xcwd" "xdg-ninja" "xdo" "xdot" "xdotool" "xh" "xsel"
    "xsettingsd" "xwallpaper" "yj" "yq-go" "z-lua" "zoxide" "zsh-autopair"
    "zsh-autosuggestions" "zsh-completions" "zsh-fzf-tab" "zsh-history-substring-search"
    "zsh-nix-shell" "zsh-you-should-use" "zsh-z"
  ];
  directRecipe = name: prev: attrs:
    prev.${name}.overrideAttrs (old: {
      inherit (attrs) version;
      src = if (old.src.outPath or null) == attrs.src.outPath then old.src else attrs.src;
    });
  recipes = lib.genAttrs direct directRecipe;

  mkOverlay = { pins, fetcher ? builtins.fetchTree }: _final: prev:
    builtins.mapAttrs (name: pin: recipes.${name} prev {
      version = versionFor name pin;
      src = fetcher pin;
    }) (lib.filterAttrs (name: _: recipes ? ${name}) pins);

  overlay = mkOverlay { pins = validatedPins; };
  selectedPins = selections:
    builtins.mapAttrs (name: selection:
      (removeAttrs validatedPins.${name} [ "lastModified" ]) // {
        inherit (selection.current) rev narHash;
      }
    ) selections;
  mkSelectedOverlay = { selections, fetcher ? builtins.fetchTree }:
    mkOverlay { pins = selectedPins selections; fetcher = fetcher; };
in
{
  inherit overlay mkOverlay validatedPins versionFor selectedPins mkSelectedOverlay;
  selectedOverlay = selections: mkSelectedOverlay { inherit selections; };
  specs = declaration.inputs;
  pinNames = builtins.attrNames validatedPins;
}
