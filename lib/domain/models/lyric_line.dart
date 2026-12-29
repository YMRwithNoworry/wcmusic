class LyricLine {
  const LyricLine({
    required this.time,
    required this.text,
    this.translation,
    this.words = const [],
  });

  final Duration time;
  final String text;
  final String? translation;
  final List<LyricWord> words;
  double progress(Duration position) {
    final now = position.inMilliseconds;
    double cursor = 0;
    for (final word in words) {
      if (now < word.start) break;
      final f = ((now - word.start) / (word.end - word.start).clamp(1, 1 << 31))
          .clamp(0.0, 1.0);
      cursor = word.offset + word.length * f;
    }
    return (cursor / text.runes.length).clamp(0.0, 1.0);
  }
}

class LyricWord {
  const LyricWord(this.start, this.end, this.offset, this.length);
  final int start, end, offset, length;
}
