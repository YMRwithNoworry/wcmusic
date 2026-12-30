class Multitrack {
  const Multitrack({
    this.enabled = false,
    this.levels = const [100, 100, 100, 100],
    this.pan = const [0, 0, 0, 0],
    this.mute = 0,
    this.solo = -1,
  });

  static const names = ['人声', '鼓组', '贝斯', '其他伴奏'];
  static const presets = {
    '人声突出': Multitrack(enabled: true, levels: [120, 80, 85, 75]),
    '节奏增强': Multitrack(enabled: true, levels: [95, 125, 120, 90]),
    '舞台感': Multitrack(
      enabled: true,
      levels: [105, 105, 100, 100],
      pan: [0, -28, 0, 32],
    ),
  };
  final bool enabled;
  final List<int> levels;
  final List<int> pan;
  final int mute;
  final int solo;

  bool muted(int i) => solo != i && mute & (1 << i) != 0;

  Multitrack toggle(bool value) => Multitrack(
    enabled: value,
    levels: levels,
    pan: pan,
    mute: mute,
    solo: solo,
  );

  Multitrack adjust(
    int i, {
    int? level,
    int? position,
    bool toggleMute = false,
    bool toggleSolo = false,
  }) {
    final l = levels.toList(), p = pan.toList();
    if (level != null) l[i] = level.clamp(0, 150);
    if (position != null) p[i] = position.clamp(-100, 100);
    final bit = 1 << i;
    return Multitrack(
      enabled: true,
      levels: l,
      pan: p,
      mute: toggleMute ? (muted(i) ? mute & ~bit : mute | bit) : mute,
      solo: toggleSolo
          ? (solo == i ? -1 : i)
          : (toggleMute && solo == i ? -1 : solo),
    );
  }

  Map<String, dynamic> toJson() => {
    'enabled': enabled,
    'levels': levels,
    'pan': pan,
    'mute': mute,
    'solo': solo,
  };

  factory Multitrack.fromJson(Map<String, dynamic> json) {
    List<int> read(String key, int min, int max, int fallback) {
      final list = json[key];
      return List.generate(
        4,
        (i) => list is List && i < list.length && list[i] is int
            ? (list[i] as int).clamp(min, max)
            : fallback,
      );
    }

    final solo = json['solo'];
    return Multitrack(
      enabled: json['enabled'] == true,
      levels: read('levels', 0, 150, 100),
      pan: read('pan', -100, 100, 0),
      mute: json['mute'] is int ? json['mute'] & 15 : 0,
      solo: solo is int && solo >= 0 && solo < 4 ? solo : -1,
    );
  }

  // 每路占一字节，低位起依次为人声、鼓、贝斯、其他伴奏。
  Map<String, int> nativeSettings(bool spatial) {
    int pack(List<int> values) {
      var v = 0;
      for (var i = 0; i < 4; i++) {
        v |= (values[i] & 255) << (8 * i);
      }
      return v.toSigned(32);
    }

    return {
      'levels': pack(levels),
      'pan': pack(pan),
      'flags':
          (enabled ? 1 : 0) |
          (mute << 1) |
          ((solo + 1) << 5) |
          (spatial ? 256 : 0),
    };
  }
}
