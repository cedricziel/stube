import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/home/home_parts.dart';
import 'package:general/home/home_today.dart';
import 'package:stube_core/stube_core.dart';

void main() {
  const today = HomePart.today;
  const photos = HomePart.photos;
  const files = HomePart.files;

  test('the_parts_keep_their_order_when_they_answer_in_time', () {
    fakeAsync((time) {
      final parts = HomeParts()..begin();
      parts.update({files}, answered: files);
      parts.update({files, photos}, answered: photos);
      expect(parts.shown, isEmpty, reason: 'Today comes first');
      parts.update({files, photos, today}, answered: today);
      expect(parts.shown, [today, photos, files]);
      expect(time.pendingTimers, isEmpty);
      parts.dispose();
    });
  });

  test('a_part_without_anything_holds_nobody_up', () {
    fakeAsync((time) {
      final parts = HomeParts()..begin();
      parts.update({files}, answered: files);
      parts.update({files}, answered: today);
      parts.update({files}, answered: photos);
      expect(parts.shown, [files]);
      parts.dispose();
    });
  });

  test('a_late_part_goes_after_what_shows_until_home_is_entered_again', () {
    fakeAsync((time) {
      final parts = HomeParts()..begin();
      parts.update({files}, answered: files);
      time.elapse(HomeParts.hold);
      expect(parts.shown, [files]);
      parts.update({files, today}, answered: today);
      expect(parts.shown, [files, today]);
      parts.begin(moving: false);
      expect(parts.shown, [files, today]);
      parts.begin();
      expect(parts.shown, [today, files]);
      parts.update({today}, answered: files);
      expect(parts.shown, [today]);
      parts.dispose();
      expect(time.pendingTimers, isEmpty);
    });
  });

  test('five_rows_with_two_kept_for_tasks', () {
    for (final (events, tasks, shownEvents, shownTasks) in [
      (5, 3, 3, 2),
      (9, 0, 5, 0),
      (9, 1, 4, 1),
      (1, 9, 1, 4),
      (0, 9, 0, 5),
      (2, 2, 2, 2),
    ]) {
      final found = HomeToday(
        events: List.filled(events, const TodayEvent(id: 'e', day: 'd')),
        tasks: List.filled(
          tasks,
          TodayTask(
            id: 't',
            listId: 'l',
            title: 'T',
            dueOn: DateTime(2026),
            overdue: false,
            assigned: true,
          ),
        ),
      );
      expect(
        (found.shownEvents.length, found.shownTasks.length),
        (shownEvents, shownTasks),
        reason: '$events events, $tasks tasks',
      );
    }
  });
}
