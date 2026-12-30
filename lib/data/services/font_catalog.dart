class OnlineFont {
  const OnlineFont(this.name, this.source, this.path, this.size, this.hash);
  final String name, source, path, hash;
  final int size;
  Uri get url => Uri.https('raw.githubusercontent.com', '/$path');
}

// 固定官方仓库的提交，下载后校验长度和 SHA-256。
const fontCatalog = [
  OnlineFont(
    '思源黑体',
    'Adobe',
    'adobe-fonts/source-han-sans/a4f7cf94edfb9d7ffbdfc4841de276358bd7e0f2/SubsetOTF/CN/SourceHanSansCN-Regular.otf',
    8429224,
    'e2bc8a2e7f37474b774fff8db758681ece40bb6947a90d571bce9dd60671a8e4',
  ),
  OnlineFont(
    '思源宋体',
    'Adobe',
    'adobe-fonts/source-han-serif/7889f11bf31170b5d092a083b357c8c8130f89e0/SubsetOTF/CN/SourceHanSerifCN-Regular.otf',
    11626108,
    '3754ea669c530e2473354f8f6d9f79680a44d7e26ec7d00eeabee4a7e0753c5d',
  ),
  OnlineFont(
    '马善政楷体',
    'Google Fonts',
    'google/fonts/d50d12f162efc7bde4ce60f64b03949c56c9f317/ofl/mashanzheng/MaShanZheng-Regular.ttf',
    5857936,
    '6d2546bb189c732a8ca29af9e22457b152387d158aa459e4ac2ce1e51788b7fb',
  ),
  OnlineFont(
    '站酷快乐体',
    'Google Fonts',
    'google/fonts/d50d12f162efc7bde4ce60f64b03949c56c9f317/ofl/zcoolkuaile/ZCOOLKuaiLe-Regular.ttf',
    1514968,
    '812a6fc1fe54b6d73a419245c32dfeba8aa33104d5be90d1cf6af082007cb71d',
  ),
];
