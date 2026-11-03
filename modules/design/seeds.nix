# Canonical list of starter user configuration files managed by StrataOS.
# `seed` is the reference path under /etc/strata/seeds/<seed>.
# `target` is relative to the user's home directory ($HOME).
# `persistent = true` indicates the file itself is a direct persistent bind-mount
# on /persist/homes/<user>/<target>, so tmpfiles seeds the backing path directly.
[
  { seed = "zshrc"; target = ".zshrc"; persistent = true; }
  { seed = "kdedefaults/kdeglobals"; target = ".config/kdedefaults/kdeglobals"; persistent = false; }
  { seed = "kdedefaults/kwinrc"; target = ".config/kdedefaults/kwinrc"; persistent = false; }
  { seed = "kdeglobals"; target = ".config/kdeglobals"; persistent = false; }
  { seed = "kwinrc"; target = ".config/kwinrc"; persistent = false; }
  { seed = "kxkbrc"; target = ".config/kxkbrc"; persistent = false; }
  { seed = "ksmserverrc"; target = ".config/ksmserverrc"; persistent = false; }
  { seed = "baloofilerc"; target = ".config/baloofilerc"; persistent = false; }
  { seed = "kitty.conf"; target = ".config/kitty/kitty.conf"; persistent = false; }
  { seed = "mpv.conf"; target = ".config/mpv/mpv.conf"; persistent = false; }
]
