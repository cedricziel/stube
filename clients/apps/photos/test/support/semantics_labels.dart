import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';

/// The data of every node in the current semantics tree.
List<SemanticsData> semanticsData(WidgetTester tester) {
  final all = <SemanticsData>[];
  void walk(SemanticsNode node) {
    all.add(node.getSemanticsData());
    node.visitChildren((child) {
      walk(child);
      return true;
    });
  }

  walk(
    tester.binding.renderViews.first.owner!.semanticsOwner!.rootSemanticsNode!,
  );
  return all;
}

/// Every non-empty label in the semantics tree.
List<String> semanticLabels(WidgetTester tester) => [
  for (final data in semanticsData(tester))
    if (data.label.isNotEmpty) data.label,
];

/// The labels of the semantics nodes that are headers.
List<String> headerLabels(WidgetTester tester) => [
  for (final data in semanticsData(tester))
    if (data.flagsCollection.isHeader) data.label,
];
