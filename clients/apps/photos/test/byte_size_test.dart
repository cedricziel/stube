import 'package:flutter_test/flutter_test.dart';
import 'package:photos/byte_size.dart';

void main() {
  test('sizes_are_said_in_decimal_units_with_one_decimal_below_100', () {
    expect(byteSize(512), '512 B');
    expect(byteSize(3200), '3.2 kB');
    expect(byteSize(281190), '281 kB');
    expect(byteSize(3200000), '3.2 MB');
    expect(byteSize(120000000), '120 MB');
    expect(byteSize(2500000000), '2.5 GB');
  });

  test('german_writes_the_decimal_with_a_comma', () {
    expect(byteSize(57700000, comma: true), '57,7 MB');
    expect(byteSize(120000000, comma: true), '120 MB');
    expect(byteSize(512, comma: true), '512 B');
  });
}
