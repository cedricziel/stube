// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

/// A `PATCH` body field that may be left out, set or cleared with an explicit `null`.
///
/// A model holds one as `Patch<T>?`: `null` leaves the field out, [Patch.set] sends the value and
/// [Patch.clear] sends `null`.
sealed class Patch<T> {
  const Patch();

  /// Sends [value].
  const factory Patch.set(T value) = PatchSet<T>;

  /// Sends an explicit `null`.
  const factory Patch.clear() = PatchClear<T>;
}

/// The value a [Patch] sets.
final class PatchSet<T> extends Patch<T> {
  const PatchSet(this.value);

  final T value;

  @override
  bool operator ==(Object other) =>
      other is PatchSet<T> && other.value == value;

  @override
  int get hashCode => Object.hash(PatchSet, value);
}

/// A [Patch] that clears the field.
final class PatchClear<T> extends Patch<T> {
  const PatchClear();

  @override
  bool operator ==(Object other) => other is PatchClear<T>;

  @override
  int get hashCode => 'PatchClear'.hashCode;
}

class AcceptedInvitation {
  const AcceptedInvitation({required this.householdId, required this.role});

  factory AcceptedInvitation.fromJson(Map<String, dynamic> json) =>
      AcceptedInvitation(
        householdId: json['household_id'] as String,
        role: json['role'] as String,
      );

  final String householdId;
  final String role;
  Map<String, dynamic> toJson() => {'household_id': householdId, 'role': role};
}

/// One item of `GET /storage/quotas`: a member's quota and usage.
class AccountQuota {
  const AccountQuota({
    required this.accountId,
    this.limitBytes,
    required this.reservedBytes,
    required this.usedBytes,
  });

  factory AccountQuota.fromJson(Map<String, dynamic> json) => AccountQuota(
    accountId: json['account_id'] as String,
    limitBytes: json['limit_bytes'] == null ? null : json['limit_bytes'] as int,
    reservedBytes: json['reserved_bytes'] as int,
    usedBytes: json['used_bytes'] as int,
  );

  final String accountId;
  final int? limitBytes;
  final int reservedBytes;
  final int usedBytes;
  Map<String, dynamic> toJson() => {
    'account_id': accountId,
    if (limitBytes != null) 'limit_bytes': limitBytes!,
    'reserved_bytes': reservedBytes,
    'used_bytes': usedBytes,
  };
}

class AccountQuotas {
  const AccountQuotas({required this.items, required this.nextCursor});

  factory AccountQuotas.fromJson(Map<String, dynamic> json) => AccountQuotas(
    items: (json['items'] as List<dynamic>)
        .map((item) => AccountQuota.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<AccountQuota> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

/// One `ActivityStreams` actor.
class ActivityActor {
  const ActivityActor({required this.id, this.name, required this.type_});

  factory ActivityActor.fromJson(Map<String, dynamic> json) => ActivityActor(
    id: json['id'] as String,
    name: json['name'] == null ? null : json['name'] as String,
    type_: json['type'] as String,
  );

  final String id;
  final String? name;
  final String type_;
  Map<String, dynamic> toJson() => {
    'id': id,
    if (name != null) 'name': name!,
    'type': type_,
  };
}

/// One `ActivityStreams` activity entry.
class ActivityEntry {
  const ActivityEntry({
    required this.actor,
    required this.id,
    required this.object,
    this.origin,
    required this.published,
    this.startTime,
    this.target,
    required this.type_,
  });

  factory ActivityEntry.fromJson(Map<String, dynamic> json) => ActivityEntry(
    actor: ActivityActor.fromJson(json['actor'] as Map<String, dynamic>),
    id: json['id'] as String,
    object: ActivityObject.fromJson(json['object'] as Map<String, dynamic>),
    origin: json['origin'] == null
        ? null
        : ActivityObject.fromJson(json['origin'] as Map<String, dynamic>),
    published: json['published'] as String,
    startTime: json['startTime'] == null ? null : json['startTime'] as String,
    target: json['target'] == null
        ? null
        : ActivityObject.fromJson(json['target'] as Map<String, dynamic>),
    type_: json['type'] as String,
  );

  final ActivityActor actor;
  final String id;
  final ActivityObject object;
  final ActivityObject? origin;
  final String published;
  final String? startTime;
  final ActivityObject? target;
  final String type_;
  Map<String, dynamic> toJson() => {
    'actor': actor.toJson(),
    'id': id,
    'object': object.toJson(),
    if (origin != null) 'origin': origin!.toJson(),
    'published': published,
    if (startTime != null) 'startTime': startTime!,
    if (target != null) 'target': target!.toJson(),
    'type': type_,
  };
}

/// An `ActivityStreams` object, tombstone, or aggregate collection.
class ActivityObject {
  const ActivityObject({
    this.id,
    this.items,
    this.name,
    this.stubeSummary,
    this.totalItems,
    required this.type_,
    this.url,
  });

  factory ActivityObject.fromJson(Map<String, dynamic> json) => ActivityObject(
    id: json['id'] == null ? null : json['id'] as String,
    items: json['items'] == null
        ? null
        : (json['items'] as List<dynamic>)
              .map(
                (item) => ActivityObject.fromJson(item as Map<String, dynamic>),
              )
              .toList(),
    name: json['name'] == null ? null : json['name'] as String,
    stubeSummary: json['stube:summary'] == null
        ? null
        : ActivitySummary.fromJson(
            json['stube:summary'] as Map<String, dynamic>,
          ),
    totalItems: json['totalItems'] == null ? null : json['totalItems'] as int,
    type_: json['type'] as String,
    url: json['url'] == null ? null : json['url'] as String,
  );

  final String? id;
  final List<ActivityObject>? items;
  final String? name;
  final ActivitySummary? stubeSummary;
  final int? totalItems;
  final String type_;
  final String? url;
  Map<String, dynamic> toJson() => {
    if (id != null) 'id': id!,
    if (items != null) 'items': items!.map((item) => item.toJson()).toList(),
    if (name != null) 'name': name!,
    if (stubeSummary != null) 'stube:summary': stubeSummary!.toJson(),
    if (totalItems != null) 'totalItems': totalItems!,
    'type': type_,
    if (url != null) 'url': url!,
  };
}

/// One `ActivityStreams` collection page.
class ActivityPage {
  const ActivityPage({
    required this.context,
    required this.id,
    this.next,
    this.nextCursor,
    required this.orderedItems,
    required this.partOf,
    required this.type_,
  });

  factory ActivityPage.fromJson(Map<String, dynamic> json) => ActivityPage(
    context: (json['@context'] as List<dynamic>)
        .map((item) => item as Object?)
        .toList(),
    id: json['id'] as String,
    next: json['next'] == null ? null : json['next'] as String,
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
    orderedItems: (json['orderedItems'] as List<dynamic>)
        .map((item) => ActivityEntry.fromJson(item as Map<String, dynamic>))
        .toList(),
    partOf: json['partOf'] as String,
    type_: json['type'] as String,
  );

  final List<Object?> context;
  final String id;
  final String? next;
  final String? nextCursor;
  final List<ActivityEntry> orderedItems;
  final String partOf;
  final String type_;
  Map<String, dynamic> toJson() => {
    '@context': context.map((item) => item).toList(),
    'id': id,
    if (next != null) 'next': next!,
    if (nextCursor != null) 'next_cursor': nextCursor!,
    'orderedItems': orderedItems.map((item) => item.toJson()).toList(),
    'partOf': partOf,
    'type': type_,
  };
}

/// Typed Stube metadata attached to an `ActivityStreams` object.
class ActivitySummary {
  const ActivitySummary({
    required this.deepLink,
    required this.icon,
    required this.id,
    this.mime,
    this.subtitle,
    required this.title,
    required this.type_,
    required this.updatedAt,
    this.webUrl,
  });

  factory ActivitySummary.fromJson(Map<String, dynamic> json) =>
      ActivitySummary(
        deepLink: json['deep_link'] as String,
        icon: json['icon'] as String,
        id: json['id'] as String,
        mime: json['mime'] == null ? null : json['mime'] as String,
        subtitle: json['subtitle'] == null ? null : json['subtitle'] as String,
        title: json['title'] as String,
        type_: json['type'] as String,
        updatedAt: json['updated_at'] as String,
        webUrl: json['web_url'] == null ? null : json['web_url'] as String,
      );

  final String deepLink;
  final String icon;
  final String id;
  final String? mime;
  final String? subtitle;
  final String title;
  final String type_;
  final String updatedAt;
  final String? webUrl;
  Map<String, dynamic> toJson() => {
    'deep_link': deepLink,
    'icon': icon,
    'id': id,
    if (mime != null) 'mime': mime!,
    if (subtitle != null) 'subtitle': subtitle!,
    'title': title,
    'type': type_,
    'updated_at': updatedAt,
    if (webUrl != null) 'web_url': webUrl!,
  };
}

class AddChore {
  const AddChore({
    required this.assignee,
    required this.dueOn,
    this.listId,
    required this.title,
  });

  factory AddChore.fromJson(Map<String, dynamic> json) => AddChore(
    assignee: json['assignee'] as String,
    dueOn: json['due_on'] as String,
    listId: json['list_id'] == null ? null : json['list_id'] as String,
    title: json['title'] as String,
  );

  final String assignee;
  final String dueOn;
  final String? listId;
  final String title;
  Map<String, dynamic> toJson() => {
    'assignee': assignee,
    'due_on': dueOn,
    if (listId != null) 'list_id': listId!,
    'title': title,
  };
}

/// The body of `POST /api/v1/admin/files/mounts`.
class AddFolder {
  const AddFolder({
    required this.label,
    required this.path,
    required this.root,
  });

  factory AddFolder.fromJson(Map<String, dynamic> json) => AddFolder(
    label: json['label'] as String,
    path: json['path'] as String,
    root: json['root'] as String,
  );

  final String label;
  final String path;
  final String root;
  Map<String, dynamic> toJson() => {'label': label, 'path': path, 'root': root};
}

class AddShoppingItem {
  const AddShoppingItem({required this.label, this.listId});

  factory AddShoppingItem.fromJson(Map<String, dynamic> json) =>
      AddShoppingItem(
        label: json['label'] as String,
        listId: json['list_id'] == null ? null : json['list_id'] as String,
      );

  final String label;
  final String? listId;
  Map<String, dynamic> toJson() => {
    'label': label,
    if (listId != null) 'list_id': listId!,
  };
}

class AddShoppingItems {
  const AddShoppingItems({required this.labels, this.listId});

  factory AddShoppingItems.fromJson(Map<String, dynamic> json) =>
      AddShoppingItems(
        labels: (json['labels'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        listId: json['list_id'] == null ? null : json['list_id'] as String,
      );

  final List<String> labels;
  final String? listId;
  Map<String, dynamic> toJson() => {
    'labels': labels.map((item) => item).toList(),
    if (listId != null) 'list_id': listId!,
  };
}

class AddedPasskey {
  const AddedPasskey({required this.id, required this.name});

  factory AddedPasskey.fromJson(Map<String, dynamic> json) =>
      AddedPasskey(id: json['id'] as String, name: json['name'] as String);

  final String id;
  final String name;
  Map<String, dynamic> toJson() => {'id': id, 'name': name};
}

class AddedShoppingItems {
  const AddedShoppingItems({required this.items});

  factory AddedShoppingItems.fromJson(Map<String, dynamic> json) =>
      AddedShoppingItems(
        items: (json['items'] as List<dynamic>)
            .map((item) => ShoppingItem.fromJson(item as Map<String, dynamic>))
            .toList(),
      );

  final List<ShoppingItem> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// A new address for a subscription. Only its owner sees it, and nobody sees it again.
class AddressDraft {
  const AddressDraft({required this.address});

  factory AddressDraft.fromJson(Map<String, dynamic> json) =>
      AddressDraft(address: json['address'] as String);

  final String address;
  Map<String, dynamic> toJson() => {'address': address};
}

class AdminAccount {
  const AdminAccount({
    required this.displayName,
    required this.id,
    required this.instanceAdmin,
    this.recoveryLinkExpiresAt,
    required this.status,
    required this.username,
  });

  factory AdminAccount.fromJson(Map<String, dynamic> json) => AdminAccount(
    displayName: json['display_name'] as String,
    id: json['id'] as String,
    instanceAdmin: json['instance_admin'] as bool,
    recoveryLinkExpiresAt: json['recovery_link_expires_at'] == null
        ? null
        : json['recovery_link_expires_at'] as String,
    status: json['status'] as String,
    username: json['username'] as String,
  );

  final String displayName;
  final String id;
  final bool instanceAdmin;
  final String? recoveryLinkExpiresAt;
  final String status;
  final String username;
  Map<String, dynamic> toJson() => {
    'display_name': displayName,
    'id': id,
    'instance_admin': instanceAdmin,
    if (recoveryLinkExpiresAt != null)
      'recovery_link_expires_at': recoveryLinkExpiresAt!,
    'status': status,
    'username': username,
  };
}

class AdminAccounts {
  const AdminAccounts({required this.items, this.nextCursor});

  factory AdminAccounts.fromJson(Map<String, dynamic> json) => AdminAccounts(
    items: (json['items'] as List<dynamic>)
        .map((item) => AdminAccount.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<AdminAccount> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// What only a folder added in the app has.
class AdminAdded {
  const AdminAdded({required this.path, required this.root, this.withheld});

  factory AdminAdded.fromJson(Map<String, dynamic> json) => AdminAdded(
    path: json['path'] as String,
    root: json['root'] as String,
    withheld: json['withheld'] == null
        ? null
        : Withheld.fromJson(json['withheld'] as String),
  );

  final String path;
  final String root;
  final Withheld? withheld;
  Map<String, dynamic> toJson() => {
    'path': path,
    'root': root,
    if (withheld != null) 'withheld': withheld!.toJson(),
  };
}

class AdminHousehold {
  const AdminHousehold({required this.id, required this.name});

  factory AdminHousehold.fromJson(Map<String, dynamic> json) =>
      AdminHousehold(id: json['id'] as String, name: json['name'] as String);

  final String id;
  final String name;
  Map<String, dynamic> toJson() => {'id': id, 'name': name};
}

class AdminHouseholds {
  const AdminHouseholds({required this.items, this.nextCursor});

  factory AdminHouseholds.fromJson(Map<String, dynamic> json) =>
      AdminHouseholds(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => AdminHousehold.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<AdminHousehold> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// A safe instance-admin summary. It includes the owning household, never the payload.
class AdminJobItem {
  const AdminJobItem({
    required this.attempt,
    required this.createdAt,
    this.errorCode,
    this.finishedAt,
    this.householdId,
    required this.id,
    required this.kind,
    required this.maxAttempts,
    required this.priority,
    required this.queue,
    required this.runAt,
    required this.state,
    required this.updatedAt,
  });

  factory AdminJobItem.fromJson(Map<String, dynamic> json) => AdminJobItem(
    attempt: json['attempt'] as int,
    createdAt: json['created_at'] as String,
    errorCode: json['error_code'] == null ? null : json['error_code'] as String,
    finishedAt: json['finished_at'] == null
        ? null
        : json['finished_at'] as String,
    householdId: json['household_id'] == null
        ? null
        : json['household_id'] as String,
    id: json['id'] as String,
    kind: json['kind'] as String,
    maxAttempts: json['max_attempts'] as int,
    priority: json['priority'] as int,
    queue: json['queue'] as String,
    runAt: json['run_at'] as String,
    state: json['state'] as String,
    updatedAt: json['updated_at'] as String,
  );

  final int attempt;
  final String createdAt;
  final String? errorCode;
  final String? finishedAt;
  final String? householdId;
  final String id;
  final String kind;
  final int maxAttempts;
  final int priority;
  final String queue;
  final String runAt;
  final String state;
  final String updatedAt;
  Map<String, dynamic> toJson() => {
    'attempt': attempt,
    'created_at': createdAt,
    if (errorCode != null) 'error_code': errorCode!,
    if (finishedAt != null) 'finished_at': finishedAt!,
    if (householdId != null) 'household_id': householdId!,
    'id': id,
    'kind': kind,
    'max_attempts': maxAttempts,
    'priority': priority,
    'queue': queue,
    'run_at': runAt,
    'state': state,
    'updated_at': updatedAt,
  };
}

/// One page of instance jobs.
class AdminJobPage {
  const AdminJobPage({required this.items, this.nextCursor});

  factory AdminJobPage.fromJson(Map<String, dynamic> json) => AdminJobPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => AdminJobItem.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<AdminJobItem> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// A configured mount as an instance admin sees it.
class AdminMount {
  const AdminMount({
    this.added,
    required this.adminHouseholds,
    required this.configuredHouseholds,
    required this.effectiveHouseholds,
    required this.id,
    required this.label,
    required this.overlapsServerFolders,
    required this.path,
    required this.readOnly,
    required this.stateAtStartup,
    this.etag,
  });

  factory AdminMount.fromJson(Map<String, dynamic> json) => AdminMount(
    added: json['added'] == null
        ? null
        : AdminAdded.fromJson(json['added'] as Map<String, dynamic>),
    adminHouseholds: (json['admin_households'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    configuredHouseholds: (json['configured_households'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    effectiveHouseholds: (json['effective_households'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    id: json['id'] as String,
    label: json['label'] as String,
    overlapsServerFolders: json['overlaps_server_folders'] as bool,
    path: json['path'] as String,
    readOnly: json['read_only'] as bool,
    stateAtStartup: json['state_at_startup'] as String,
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final AdminAdded? added;
  final List<String> adminHouseholds;
  final List<String> configuredHouseholds;
  final List<String> effectiveHouseholds;
  final String id;
  final String label;
  final bool overlapsServerFolders;
  final String path;
  final bool readOnly;
  final String stateAtStartup;
  final String? etag;
  Map<String, dynamic> toJson() => {
    if (added != null) 'added': added!.toJson(),
    'admin_households': adminHouseholds.map((item) => item).toList(),
    'configured_households': configuredHouseholds.map((item) => item).toList(),
    'effective_households': effectiveHouseholds.map((item) => item).toList(),
    'id': id,
    'label': label,
    'overlaps_server_folders': overlapsServerFolders,
    'path': path,
    'read_only': readOnly,
    'state_at_startup': stateAtStartup,
  };
}

/// The body of `GET /api/v1/admin/files/mounts`.
class AdminMounts {
  const AdminMounts({required this.items, this.etag});

  factory AdminMounts.fromJson(Map<String, dynamic> json) => AdminMounts(
    items: (json['items'] as List<dynamic>)
        .map((item) => AdminMount.fromJson(item as Map<String, dynamic>))
        .toList(),
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final List<AdminMount> items;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// An album reference embedded in track responses.
class AlbumCredit {
  const AlbumCredit({this.artwork, required this.id, required this.title});

  factory AlbumCredit.fromJson(Map<String, dynamic> json) => AlbumCredit(
    artwork: json['artwork'] == null ? null : json['artwork'] as String,
    id: json['id'] as String,
    title: json['title'] as String,
  );

  final String? artwork;
  final String id;
  final String title;
  Map<String, dynamic> toJson() => {
    if (artwork != null) 'artwork': artwork!,
    'id': id,
    'title': title,
  };
}

/// A caller-visible album with tracks grouped by disc.
class AlbumDetail {
  const AlbumDetail({
    this.artwork,
    required this.compilation,
    required this.discs,
    required this.durationMs,
    required this.id,
    required this.title,
    required this.trackCount,
    this.year,
  });

  factory AlbumDetail.fromJson(Map<String, dynamic> json) => AlbumDetail(
    artwork: json['artwork'] == null ? null : json['artwork'] as String,
    compilation: json['compilation'] as bool,
    discs: (json['discs'] as List<dynamic>)
        .map((item) => Disc.fromJson(item as Map<String, dynamic>))
        .toList(),
    durationMs: json['duration_ms'] as int,
    id: json['id'] as String,
    title: json['title'] as String,
    trackCount: json['track_count'] as int,
    year: json['year'] == null ? null : json['year'] as int,
  );

  final String? artwork;
  final bool compilation;
  final List<Disc> discs;
  final int durationMs;
  final String id;
  final String title;
  final int trackCount;
  final int? year;
  Map<String, dynamic> toJson() => {
    if (artwork != null) 'artwork': artwork!,
    'compilation': compilation,
    'discs': discs.map((item) => item.toJson()).toList(),
    'duration_ms': durationMs,
    'id': id,
    'title': title,
    'track_count': trackCount,
    if (year != null) 'year': year!,
  };
}

/// A page of caller-visible album summaries.
class AlbumPage {
  const AlbumPage({required this.items, this.nextCursor});

  factory AlbumPage.fromJson(Map<String, dynamic> json) => AlbumPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => AlbumSummary.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<AlbumSummary> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// One album in a paginated album response.
class AlbumSummary {
  const AlbumSummary({
    this.artwork,
    required this.compilation,
    required this.durationMs,
    required this.id,
    required this.title,
    required this.trackCount,
    this.year,
  });

  factory AlbumSummary.fromJson(Map<String, dynamic> json) => AlbumSummary(
    artwork: json['artwork'] == null ? null : json['artwork'] as String,
    compilation: json['compilation'] as bool,
    durationMs: json['duration_ms'] as int,
    id: json['id'] as String,
    title: json['title'] as String,
    trackCount: json['track_count'] as int,
    year: json['year'] == null ? null : json['year'] as int,
  );

  final String? artwork;
  final bool compilation;
  final int durationMs;
  final String id;
  final String title;
  final int trackCount;
  final int? year;
  Map<String, dynamic> toJson() => {
    if (artwork != null) 'artwork': artwork!,
    'compilation': compilation,
    'duration_ms': durationMs,
    'id': id,
    'title': title,
    'track_count': trackCount,
    if (year != null) 'year': year!,
  };
}

/// A track in an album detail response.
class AlbumTrack {
  const AlbumTrack({
    required this.artists,
    this.durationMs,
    required this.id,
    required this.title,
    this.trackNumber,
  });

  factory AlbumTrack.fromJson(Map<String, dynamic> json) => AlbumTrack(
    artists: (json['artists'] as List<dynamic>)
        .map((item) => ArtistCredit.fromJson(item as Map<String, dynamic>))
        .toList(),
    durationMs: json['duration_ms'] == null ? null : json['duration_ms'] as int,
    id: json['id'] as String,
    title: json['title'] as String,
    trackNumber: json['track_number'] == null
        ? null
        : json['track_number'] as int,
  );

  final List<ArtistCredit> artists;
  final int? durationMs;
  final String id;
  final String title;
  final int? trackNumber;
  Map<String, dynamic> toJson() => {
    'artists': artists.map((item) => item.toJson()).toList(),
    if (durationMs != null) 'duration_ms': durationMs!,
    'id': id,
    'title': title,
    if (trackNumber != null) 'track_number': trackNumber!,
  };
}

/// An app a module offers beside its own navigation entry (notes-app design D1). Clients
/// show it like a module of its own, with the module's web bundle; it is on exactly when
/// the module is, and reading the module is what it takes to open it.
class AppEntry {
  const AppEntry({required this.id, required this.nav, required this.routes});

  factory AppEntry.fromJson(Map<String, dynamic> json) => AppEntry(
    id: json['id'] as String,
    nav: NavEntry.fromJson(json['nav'] as Map<String, dynamic>),
    routes: (json['routes'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
  );

  final String id;
  final NavEntry nav;
  final List<String> routes;
  Map<String, dynamic> toJson() => {
    'id': id,
    'nav': nav.toJson(),
    'routes': routes.map((item) => item).toList(),
  };
}

class AppPassword {
  const AppPassword({
    required this.createdAt,
    required this.householdId,
    required this.id,
    required this.lastUsedAt,
    required this.name,
    required this.prefix,
    required this.scopes,
  });

  factory AppPassword.fromJson(Map<String, dynamic> json) => AppPassword(
    createdAt: json['created_at'] as String,
    householdId: json['household_id'] as String,
    id: json['id'] as String,
    lastUsedAt: json['last_used_at'] == null
        ? null
        : json['last_used_at'] as String,
    name: json['name'] as String,
    prefix: json['prefix'] as String,
    scopes: (json['scopes'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
  );

  final String createdAt;
  final String householdId;
  final String id;
  final String? lastUsedAt;
  final String name;
  final String prefix;
  final List<String> scopes;
  Map<String, dynamic> toJson() => {
    'created_at': createdAt,
    'household_id': householdId,
    'id': id,
    'last_used_at': lastUsedAt,
    'name': name,
    'prefix': prefix,
    'scopes': scopes.map((item) => item).toList(),
  };
}

class AppPasswordRequest {
  const AppPasswordRequest({required this.name, this.scopes});

  factory AppPasswordRequest.fromJson(Map<String, dynamic> json) =>
      AppPasswordRequest(
        name: json['name'] as String,
        scopes: json['scopes'] == null
            ? null
            : (json['scopes'] as List<dynamic>)
                  .map((item) => item as String)
                  .toList(),
      );

  final String name;
  final List<String>? scopes;
  Map<String, dynamic> toJson() => {
    'name': name,
    if (scopes != null) 'scopes': scopes!.map((item) => item).toList(),
  };
}

class AppPasswords {
  const AppPasswords({required this.items, required this.nextCursor});

  factory AppPasswords.fromJson(Map<String, dynamic> json) => AppPasswords(
    items: (json['items'] as List<dynamic>)
        .map((item) => AppPassword.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<AppPassword> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

/// An album associated with a caller-visible artist.
class ArtistAlbum {
  const ArtistAlbum({
    this.artwork,
    required this.id,
    required this.title,
    required this.trackCount,
    this.year,
  });

  factory ArtistAlbum.fromJson(Map<String, dynamic> json) => ArtistAlbum(
    artwork: json['artwork'] == null ? null : json['artwork'] as String,
    id: json['id'] as String,
    title: json['title'] as String,
    trackCount: json['track_count'] as int,
    year: json['year'] == null ? null : json['year'] as int,
  );

  final String? artwork;
  final String id;
  final String title;
  final int trackCount;
  final int? year;
  Map<String, dynamic> toJson() => {
    if (artwork != null) 'artwork': artwork!,
    'id': id,
    'title': title,
    'track_count': trackCount,
    if (year != null) 'year': year!,
  };
}

/// An artist credit attached to an album track.
class ArtistCredit {
  const ArtistCredit({required this.id, required this.name});

  factory ArtistCredit.fromJson(Map<String, dynamic> json) =>
      ArtistCredit(id: json['id'] as String, name: json['name'] as String);

  final String id;
  final String name;
  Map<String, dynamic> toJson() => {'id': id, 'name': name};
}

/// Caller-visible artist details, albums and appearances.
class ArtistDetail {
  const ArtistDetail({
    required this.albumCount,
    required this.albums,
    required this.appearsOn,
    this.artwork,
    required this.id,
    required this.name,
    required this.trackCount,
  });

  factory ArtistDetail.fromJson(Map<String, dynamic> json) => ArtistDetail(
    albumCount: json['album_count'] as int,
    albums: (json['albums'] as List<dynamic>)
        .map((item) => ArtistAlbum.fromJson(item as Map<String, dynamic>))
        .toList(),
    appearsOn: (json['appears_on'] as List<dynamic>)
        .map((item) => ArtistAlbum.fromJson(item as Map<String, dynamic>))
        .toList(),
    artwork: json['artwork'] == null ? null : json['artwork'] as String,
    id: json['id'] as String,
    name: json['name'] as String,
    trackCount: json['track_count'] as int,
  );

  final int albumCount;
  final List<ArtistAlbum> albums;
  final List<ArtistAlbum> appearsOn;
  final String? artwork;
  final String id;
  final String name;
  final int trackCount;
  Map<String, dynamic> toJson() => {
    'album_count': albumCount,
    'albums': albums.map((item) => item.toJson()).toList(),
    'appears_on': appearsOn.map((item) => item.toJson()).toList(),
    if (artwork != null) 'artwork': artwork!,
    'id': id,
    'name': name,
    'track_count': trackCount,
  };
}

/// A page of caller-visible artist summaries.
class ArtistPage {
  const ArtistPage({required this.items, this.nextCursor});

  factory ArtistPage.fromJson(Map<String, dynamic> json) => ArtistPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => ArtistSummary.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<ArtistSummary> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// One caller-visible artist in a paginated response.
class ArtistSummary {
  const ArtistSummary({
    required this.albumCount,
    this.artwork,
    required this.id,
    required this.name,
    required this.trackCount,
  });

  factory ArtistSummary.fromJson(Map<String, dynamic> json) => ArtistSummary(
    albumCount: json['album_count'] as int,
    artwork: json['artwork'] == null ? null : json['artwork'] as String,
    id: json['id'] as String,
    name: json['name'] as String,
    trackCount: json['track_count'] as int,
  );

  final int albumCount;
  final String? artwork;
  final String id;
  final String name;
  final int trackCount;
  Map<String, dynamic> toJson() => {
    'album_count': albumCount,
    if (artwork != null) 'artwork': artwork!,
    'id': id,
    'name': name,
    'track_count': trackCount,
  };
}

/// The body of `POST /mounts`.
class AttachMount {
  const AttachMount({
    required this.configId,
    required this.name,
    required this.parent,
  });

  factory AttachMount.fromJson(Map<String, dynamic> json) => AttachMount(
    configId: json['config_id'] as String,
    name: json['name'] as String,
    parent: json['parent'] as String,
  );

  final String configId;
  final String name;
  final String parent;
  Map<String, dynamic> toJson() => {
    'config_id': configId,
    'name': name,
    'parent': parent,
  };
}

/// The body of the mount listings.
class AttachedMounts {
  const AttachedMounts({required this.items});

  factory AttachedMounts.fromJson(Map<String, dynamic> json) => AttachedMounts(
    items: (json['items'] as List<dynamic>)
        .map((item) => MountItem.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<MountItem> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// Which roles a household audience covers.
enum Audience {
  members('members'),
  everyone('everyone');

  const Audience(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static Audience fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown Audience: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// One audit entry.
class AuditItem {
  const AuditItem({
    required this.action,
    this.actorId,
    required this.actorType,
    this.clientId,
    this.expiresAt,
    required this.id,
    required this.object,
    required this.occurredAt,
    this.relation,
    this.requestId,
    this.subject,
    this.subjectRelation,
  });

  factory AuditItem.fromJson(Map<String, dynamic> json) => AuditItem(
    action: json['action'] as String,
    actorId: json['actor_id'] == null ? null : json['actor_id'] as String,
    actorType: json['actor_type'] as String,
    clientId: json['client_id'] == null ? null : json['client_id'] as String,
    expiresAt: json['expires_at'] == null ? null : json['expires_at'] as String,
    id: json['id'] as String,
    object: json['object'] as String,
    occurredAt: json['occurred_at'] as String,
    relation: json['relation'] == null ? null : json['relation'] as String,
    requestId: json['request_id'] == null ? null : json['request_id'] as String,
    subject: json['subject'] == null ? null : json['subject'] as String,
    subjectRelation: json['subject_relation'] == null
        ? null
        : json['subject_relation'] as String,
  );

  final String action;
  final String? actorId;
  final String actorType;
  final String? clientId;
  final String? expiresAt;
  final String id;
  final String object;
  final String occurredAt;
  final String? relation;
  final String? requestId;
  final String? subject;
  final String? subjectRelation;
  Map<String, dynamic> toJson() => {
    'action': action,
    if (actorId != null) 'actor_id': actorId!,
    'actor_type': actorType,
    if (clientId != null) 'client_id': clientId!,
    if (expiresAt != null) 'expires_at': expiresAt!,
    'id': id,
    'object': object,
    'occurred_at': occurredAt,
    if (relation != null) 'relation': relation!,
    if (requestId != null) 'request_id': requestId!,
    if (subject != null) 'subject': subject!,
    if (subjectRelation != null) 'subject_relation': subjectRelation!,
  };
}

/// One page of the audit log.
class AuditPage {
  const AuditPage({required this.items, this.nextCursor});

  factory AuditPage.fromJson(Map<String, dynamic> json) => AuditPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => AuditItem.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<AuditItem> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// A configured mount the household may attach.
class AvailableMount {
  const AvailableMount({
    required this.attached,
    required this.configId,
    required this.label,
  });

  factory AvailableMount.fromJson(Map<String, dynamic> json) => AvailableMount(
    attached: json['attached'] as bool,
    configId: json['config_id'] as String,
    label: json['label'] as String,
  );

  final bool attached;
  final String configId;
  final String label;
  Map<String, dynamic> toJson() => {
    'attached': attached,
    'config_id': configId,
    'label': label,
  };
}

/// The body of the mount listings.
class AvailableMounts {
  const AvailableMounts({required this.items});

  factory AvailableMounts.fromJson(Map<String, dynamic> json) =>
      AvailableMounts(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => AvailableMount.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<AvailableMount> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// Who the UI manifest lists a provider for. Listing grants nothing: the read operation
/// authorizes every request.
enum BackgroundActivityAudience {
  moduleReader('module_reader'),
  householdManager('household_manager');

  const BackgroundActivityAudience(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static BackgroundActivityAudience fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () =>
        throw FormatException('Unknown BackgroundActivityAudience: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// What a module advertises so the shell can show its background work.
///
/// Unlike other contributions, an invalid or over-budget provider does not abort
/// startup: the registry leaves it out and reports it in
/// [`Collected::refused`](crate::contributions::Collected::refused). As WIT it is
/// `contribution { kind: "background-activity", key: id, payload-json }`.
class BackgroundActivityProvider {
  const BackgroundActivityProvider({
    required this.audience,
    this.details,
    required this.icon,
    required this.id,
    required this.label,
    this.phaseLabels,
    required this.read,
    required this.tool,
  });

  factory BackgroundActivityProvider.fromJson(Map<String, dynamic> json) =>
      BackgroundActivityProvider(
        audience: BackgroundActivityAudience.fromJson(
          json['audience'] as String,
        ),
        details: json['details'] == null ? null : json['details'] as String,
        icon: json['icon'] as String,
        id: json['id'] as String,
        label: json['label'] as String,
        phaseLabels: json['phase_labels'] == null
            ? null
            : (json['phase_labels'] as Map<String, dynamic>).map(
                (key, item) => MapEntry(key, item as String),
              ),
        read: json['read'] as String,
        tool: json['tool'] as String,
      );

  final BackgroundActivityAudience audience;
  final String? details;
  final String icon;
  final String id;
  final String label;
  final Map<String, String>? phaseLabels;
  final String read;
  final String tool;
  Map<String, dynamic> toJson() => {
    'audience': audience.toJson(),
    if (details != null) 'details': details!,
    'icon': icon,
    'id': id,
    'label': label,
    if (phaseLabels != null)
      'phase_labels': phaseLabels!.map((key, item) => MapEntry(key, item)),
    'read': read,
    'tool': tool,
  };
}

/// Why an instance admin should hear about the backups without looking.
enum BackupAlert {
  full('full'),
  failing('failing'),
  stopped('stopped');

  const BackupAlert(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static BackupAlert fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown BackupAlert: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// How a backup attempt ended.
enum BackupOutcome {
  ok('ok'),
  full('full'),
  failed('failed');

  const BackupOutcome(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static BackupOutcome fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown BackupOutcome: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// What `GET /api/v1/system/backup` returns.
class BackupReport {
  const BackupReport({this.alert, this.backup, this.lastUpdate});

  factory BackupReport.fromJson(Map<String, dynamic> json) => BackupReport(
    alert: json['alert'] == null
        ? null
        : BackupAlert.fromJson(json['alert'] as String),
    backup: json['backup'] == null
        ? null
        : BackupStatus.fromJson(json['backup'] as Map<String, dynamic>),
    lastUpdate: json['last_update'] == null
        ? null
        : LastUpdate.fromJson(json['last_update'] as Map<String, dynamic>),
  );

  final BackupAlert? alert;
  final BackupStatus? backup;
  final LastUpdate? lastUpdate;
  Map<String, dynamic> toJson() => {
    if (alert != null) 'alert': alert!.toJson(),
    if (backup != null) 'backup': backup!.toJson(),
    if (lastUpdate != null) 'last_update': lastUpdate!.toJson(),
  };
}

/// How the backups went.
class BackupStatus {
  const BackupStatus({
    required this.lastAttemptAt,
    required this.lastOutcome,
    this.lastSuccessAt,
  });

  factory BackupStatus.fromJson(Map<String, dynamic> json) => BackupStatus(
    lastAttemptAt: DateTime.parse(json['last_attempt_at'] as String),
    lastOutcome: BackupOutcome.fromJson(json['last_outcome'] as String),
    lastSuccessAt: json['last_success_at'] == null
        ? null
        : DateTime.parse(json['last_success_at'] as String),
  );

  final DateTime lastAttemptAt;
  final BackupOutcome lastOutcome;
  final DateTime? lastSuccessAt;
  Map<String, dynamic> toJson() => {
    'last_attempt_at': lastAttemptAt.toUtc().toIso8601String(),
    'last_outcome': lastOutcome.toJson(),
    if (lastSuccessAt != null)
      'last_success_at': lastSuccessAt!.toUtc().toIso8601String(),
  };
}

/// `{ "hashes": ["<blake3>", …] }`.
class BlobCheckRequest {
  const BlobCheckRequest({required this.hashes});

  factory BlobCheckRequest.fromJson(Map<String, dynamic> json) =>
      BlobCheckRequest(
        hashes: (json['hashes'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
      );

  final List<String> hashes;
  Map<String, dynamic> toJson() => {
    'hashes': hashes.map((item) => item).toList(),
  };
}

/// Which hashes the caller's account holds, and which it does not.
class BlobCheckResponse {
  const BlobCheckResponse({required this.absent, required this.present});

  factory BlobCheckResponse.fromJson(Map<String, dynamic> json) =>
      BlobCheckResponse(
        absent: (json['absent'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        present: (json['present'] as List<dynamic>)
            .map((item) => BlobPresent.fromJson(item as Map<String, dynamic>))
            .toList(),
      );

  final List<String> absent;
  final List<BlobPresent> present;
  Map<String, dynamic> toJson() => {
    'absent': absent.map((item) => item).toList(),
    'present': present.map((item) => item.toJson()).toList(),
  };
}

/// A hash the caller's account holds.
class BlobPresent {
  const BlobPresent({required this.blake3, required this.expiresAt});

  factory BlobPresent.fromJson(Map<String, dynamic> json) => BlobPresent(
    blake3: json['blake3'] as String,
    expiresAt: DateTime.parse(json['expires_at'] as String),
  );

  final String blake3;
  final DateTime expiresAt;
  Map<String, dynamic> toJson() => {
    'blake3': blake3,
    'expires_at': expiresAt.toUtc().toIso8601String(),
  };
}

/// The completion result of an upload.
class BlobUploadCompletion {
  const BlobUploadCompletion({
    required this.blake3,
    required this.claimExpiresAt,
    this.mediaType,
    required this.sha256,
    required this.size,
    required this.uploadId,
  });

  factory BlobUploadCompletion.fromJson(Map<String, dynamic> json) =>
      BlobUploadCompletion(
        blake3: json['blake3'] as String,
        claimExpiresAt: DateTime.parse(json['claim_expires_at'] as String),
        mediaType: json['media_type'] == null
            ? null
            : json['media_type'] as String,
        sha256: json['sha256'] as String,
        size: json['size'] as int,
        uploadId: json['upload_id'] as String,
      );

  final String blake3;
  final DateTime claimExpiresAt;
  final String? mediaType;
  final String sha256;
  final int size;
  final String uploadId;
  Map<String, dynamic> toJson() => {
    'blake3': blake3,
    'claim_expires_at': claimExpiresAt.toUtc().toIso8601String(),
    if (mediaType != null) 'media_type': mediaType!,
    'sha256': sha256,
    'size': size,
    'upload_id': uploadId,
  };
}

/// What a birthday says beside its name and day.
class CalendarBirthday {
  const CalendarBirthday({required this.age});

  factory CalendarBirthday.fromJson(Map<String, dynamic> json) =>
      CalendarBirthday(age: json['age'] == null ? null : json['age'] as int);

  final int? age;
  Map<String, dynamic> toJson() => {'age': age};
}

/// What changes for everyone who sees the calendar.
class CalendarChange {
  const CalendarChange({this.colour, this.name});

  factory CalendarChange.fromJson(Map<String, dynamic> json) => CalendarChange(
    colour: json.containsKey('colour')
        ? (json['colour'] == null
              ? const Patch.clear()
              : Patch.set(json['colour'] as String))
        : null,
    name: json.containsKey('name')
        ? (json['name'] == null
              ? const Patch.clear()
              : Patch.set(json['name'] as String))
        : null,
  );

  final Patch<String>? colour;
  final Patch<String>? name;
  Map<String, dynamic> toJson() => {
    if (colour != null)
      'colour': switch (colour!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (name != null)
      'name': switch (name!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
  };
}

/// The calendars that the caller can read.
class CalendarCollections {
  const CalendarCollections({required this.items});

  factory CalendarCollections.fromJson(Map<String, dynamic> json) =>
      CalendarCollections(
        items: (json['items'] as List<dynamic>)
            .map((item) => CalendarInfo.fromJson(item as Map<String, dynamic>))
            .toList(),
      );

  final List<CalendarInfo> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// The colour of a calendar, by name.
enum CalendarColour {
  teal('teal'),
  blue('blue'),
  purple('purple'),
  pink('pink'),
  red('red'),
  orange('orange'),
  green('green'),
  grey('grey');

  const CalendarColour(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static CalendarColour fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown CalendarColour: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// What changes for the caller only. What is left out stays as it is.
class CalendarDisplay {
  const CalendarDisplay({this.colour, this.hidden});

  factory CalendarDisplay.fromJson(Map<String, dynamic> json) =>
      CalendarDisplay(
        colour: json.containsKey('colour')
            ? (json['colour'] == null
                  ? const Patch.clear()
                  : Patch.set(json['colour'] as String))
            : null,
        hidden: json.containsKey('hidden')
            ? (json['hidden'] == null
                  ? const Patch.clear()
                  : Patch.set(json['hidden'] as bool))
            : null,
      );

  final Patch<String>? colour;
  final Patch<bool>? hidden;
  Map<String, dynamic> toJson() => {
    if (colour != null)
      'colour': switch (colour!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (hidden != null)
      'hidden': switch (hidden!) {
        PatchSet<bool>(:final value) => value,
        PatchClear<bool>() => null,
      },
  };
}

/// A calendar to add. Only the person who adds it sees it.
class CalendarDraft {
  const CalendarDraft({this.colour, required this.name});

  factory CalendarDraft.fromJson(Map<String, dynamic> json) => CalendarDraft(
    colour: json['colour'] == null ? null : json['colour'] as String,
    name: json['name'] as String,
  );

  final String? colour;
  final String name;
  Map<String, dynamic> toJson() => {
    if (colour != null) 'colour': colour!,
    'name': name,
  };
}

/// An event that now ends before a day from which on another one goes on.
class CalendarEndedEvent {
  const CalendarEndedEvent({required this.etag, required this.id});

  factory CalendarEndedEvent.fromJson(Map<String, dynamic> json) =>
      CalendarEndedEvent(
        etag: json['etag'] as String,
        id: json['id'] as String,
      );

  final String etag;
  final String id;
  Map<String, dynamic> toJson() => {'etag': etag, 'id': id};
}

/// An event as it is stored, and as a form shows it.
class CalendarEvent {
  const CalendarEvent({
    required this.etag,
    required this.event,
    required this.hasReminder,
    required this.ical,
  });

  factory CalendarEvent.fromJson(Map<String, dynamic> json) => CalendarEvent(
    etag: json['etag'] as String,
    event: json['event'] == null
        ? null
        : CalendarEventFields.fromJson(json['event'] as Map<String, dynamic>),
    hasReminder: json['has_reminder'] as bool,
    ical: json['ical'] as String,
  );

  final String etag;
  final CalendarEventFields? event;
  final bool hasReminder;
  final String ical;
  Map<String, dynamic> toJson() => {
    'etag': etag,
    'event': event?.toJson(),
    'has_reminder': hasReminder,
    'ical': ical,
  };
}

/// What to change about an event. What is left out stays as it is.
class CalendarEventChange {
  const CalendarEventChange({
    this.andFollowing,
    this.discardChangedDays,
    this.end,
    this.location,
    this.notes,
    this.recurrenceId,
    this.reminders,
    this.repeat,
    this.start,
    this.title,
  });

  factory CalendarEventChange.fromJson(Map<String, dynamic> json) =>
      CalendarEventChange(
        andFollowing: json['and_following'] == null
            ? null
            : json['and_following'] as bool,
        discardChangedDays: json['discard_changed_days'] == null
            ? null
            : json['discard_changed_days'] as bool,
        end: json['end'] == null
            ? null
            : CalendarMoment.fromJson(json['end'] as Map<String, dynamic>),
        location: json.containsKey('location')
            ? (json['location'] == null
                  ? const Patch.clear()
                  : Patch.set(json['location'] as String))
            : null,
        notes: json.containsKey('notes')
            ? (json['notes'] == null
                  ? const Patch.clear()
                  : Patch.set(json['notes'] as String))
            : null,
        recurrenceId: json['recurrence_id'] == null
            ? null
            : json['recurrence_id'] as String,
        reminders: json['reminders'] == null
            ? null
            : (json['reminders'] as List<dynamic>)
                  .map(
                    (item) =>
                        CalendarReminder.fromJson(item as Map<String, dynamic>),
                  )
                  .toList(),
        repeat: json.containsKey('repeat')
            ? (json['repeat'] == null
                  ? const Patch.clear()
                  : Patch.set(
                      CalendarRepeat.fromJson(
                        json['repeat'] as Map<String, dynamic>,
                      ),
                    ))
            : null,
        start: json['start'] == null
            ? null
            : CalendarMoment.fromJson(json['start'] as Map<String, dynamic>),
        title: json['title'] == null ? null : json['title'] as String,
      );

  final bool? andFollowing;
  final bool? discardChangedDays;
  final CalendarMoment? end;
  final Patch<String>? location;
  final Patch<String>? notes;
  final String? recurrenceId;
  final List<CalendarReminder>? reminders;
  final Patch<CalendarRepeat>? repeat;
  final CalendarMoment? start;
  final String? title;
  Map<String, dynamic> toJson() => {
    if (andFollowing != null) 'and_following': andFollowing!,
    if (discardChangedDays != null) 'discard_changed_days': discardChangedDays!,
    if (end != null) 'end': end!.toJson(),
    if (location != null)
      'location': switch (location!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (notes != null)
      'notes': switch (notes!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (recurrenceId != null) 'recurrence_id': recurrenceId!,
    if (reminders != null)
      'reminders': reminders!.map((item) => item.toJson()).toList(),
    if (repeat != null)
      'repeat': switch (repeat!) {
        PatchSet<CalendarRepeat>(:final value) => value.toJson(),
        PatchClear<CalendarRepeat>() => null,
      },
    if (start != null) 'start': start!.toJson(),
    if (title != null) 'title': title!,
  };
}

/// What a person can say about an event.
class CalendarEventFields {
  const CalendarEventFields({
    required this.calendar,
    required this.end,
    required this.location,
    required this.notes,
    this.reminders,
    required this.repeat,
    required this.start,
    required this.title,
  });

  factory CalendarEventFields.fromJson(Map<String, dynamic> json) =>
      CalendarEventFields(
        calendar: json['calendar'] as String,
        end: CalendarMoment.fromJson(json['end'] as Map<String, dynamic>),
        location: json['location'] == null ? null : json['location'] as String,
        notes: json['notes'] == null ? null : json['notes'] as String,
        reminders: json['reminders'] == null
            ? null
            : (json['reminders'] as List<dynamic>)
                  .map(
                    (item) =>
                        CalendarReminder.fromJson(item as Map<String, dynamic>),
                  )
                  .toList(),
        repeat: json['repeat'] == null
            ? null
            : CalendarRepeat.fromJson(json['repeat'] as Map<String, dynamic>),
        start: CalendarMoment.fromJson(json['start'] as Map<String, dynamic>),
        title: json['title'] as String,
      );

  final String calendar;
  final CalendarMoment end;
  final String? location;
  final String? notes;
  final List<CalendarReminder>? reminders;
  final CalendarRepeat? repeat;
  final CalendarMoment start;
  final String title;
  Map<String, dynamic> toJson() => {
    'calendar': calendar,
    'end': end.toJson(),
    'location': location,
    'notes': notes,
    if (reminders != null)
      'reminders': reminders!.map((item) => item.toJson()).toList(),
    'repeat': repeat?.toJson(),
    'start': start.toJson(),
    'title': title,
  };
}

/// How often an event repeats.
enum CalendarFrequency {
  daily('daily'),
  weekly('weekly'),
  monthly('monthly'),
  yearly('yearly'),
  custom('custom');

  const CalendarFrequency(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static CalendarFrequency fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown CalendarFrequency: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

class CalendarImport {
  const CalendarImport({this.calendar, required this.ical});

  factory CalendarImport.fromJson(Map<String, dynamic> json) => CalendarImport(
    calendar: json['calendar'] == null ? null : json['calendar'] as String,
    ical: json['ical'] as String,
  );

  final String? calendar;
  final String ical;
  Map<String, dynamic> toJson() => {
    if (calendar != null) 'calendar': calendar!,
    'ical': ical,
  };
}

/// The parts of the file that are left out for one reason.
class CalendarImportLeftOut {
  const CalendarImportLeftOut({
    required this.count,
    required this.parts,
    required this.reason,
  });

  factory CalendarImportLeftOut.fromJson(Map<String, dynamic> json) =>
      CalendarImportLeftOut(
        count: json['count'] as int,
        parts: (json['parts'] as List<dynamic>)
            .map(
              (item) =>
                  CalendarImportPart.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        reason: CalendarImportReason.fromJson(json['reason'] as String),
      );

  final int count;
  final List<CalendarImportPart> parts;
  final CalendarImportReason reason;
  Map<String, dynamic> toJson() => {
    'count': count,
    'parts': parts.map((item) => item.toJson()).toList(),
    'reason': reason.toJson(),
  };
}

/// A part of the file that is not imported.
class CalendarImportPart {
  const CalendarImportPart({required this.line, required this.title});

  factory CalendarImportPart.fromJson(Map<String, dynamic> json) =>
      CalendarImportPart(
        line: json['line'] as int,
        title: json['title'] == null ? null : json['title'] as String,
      );

  final int line;
  final String? title;
  Map<String, dynamic> toJson() => {'line': line, 'title': title};
}

/// Why a part of the file is not imported.
enum CalendarImportReason {
  private('private'),
  mayBePrivate('may_be_private'),
  task('task'),
  journal('journal'),
  repeated('repeated'),
  tooLarge('too_large'),
  unreadable('unreadable'),
  other('other');

  const CalendarImportReason(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static CalendarImportReason fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown CalendarImportReason: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// What an import does, or did. The counts are of events with all their days.
class CalendarImportReport {
  const CalendarImportReport({
    required this.calendar,
    required this.different,
    required this.dryRun,
    required this.leftOut,
    required this.new_,
    required this.private,
    required this.privateUnclear,
    required this.replaced,
    required this.same,
  });

  factory CalendarImportReport.fromJson(Map<String, dynamic> json) =>
      CalendarImportReport(
        calendar: json['calendar'] as String,
        different: json['different'] as int,
        dryRun: json['dry_run'] as bool,
        leftOut: (json['left_out'] as List<dynamic>)
            .map(
              (item) =>
                  CalendarImportLeftOut.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        new_: json['new'] as int,
        private: json['private'] as int,
        privateUnclear: json['private_unclear'] as bool,
        replaced: json['replaced'] as int,
        same: json['same'] as int,
      );

  final String calendar;
  final int different;
  final bool dryRun;
  final List<CalendarImportLeftOut> leftOut;
  final int new_;
  final int private;
  final bool privateUnclear;
  final int replaced;
  final int same;
  Map<String, dynamic> toJson() => {
    'calendar': calendar,
    'different': different,
    'dry_run': dryRun,
    'left_out': leftOut.map((item) => item.toJson()).toList(),
    'new': new_,
    'private': private,
    'private_unclear': privateUnclear,
    'replaced': replaced,
    'same': same,
  };
}

/// A calendar that the caller can read.
class CalendarInfo {
  const CalendarInfo({
    this.birthdays,
    this.calendarColour,
    required this.canChange,
    this.canTakeOver,
    required this.colour,
    required this.events,
    required this.hidden,
    required this.id,
    required this.kind,
    required this.name,
    this.owner,
    this.people,
    this.restorableUntil,
    required this.seenBy,
    this.subscription,
  });

  factory CalendarInfo.fromJson(Map<String, dynamic> json) => CalendarInfo(
    birthdays: json['birthdays'] == null ? null : json['birthdays'] as bool,
    calendarColour: json['calendar_colour'] == null
        ? null
        : CalendarColour.fromJson(json['calendar_colour'] as String),
    canChange: json['can_change'] as bool,
    canTakeOver: json['can_take_over'] == null
        ? null
        : json['can_take_over'] as bool,
    colour: CalendarColour.fromJson(json['colour'] as String),
    events: json['events'] as int,
    hidden: json['hidden'] as bool,
    id: json['id'] as String,
    kind: CalendarKind.fromJson(json['kind'] as String),
    name: json['name'] as String,
    owner: json['owner'] == null ? null : json['owner'] as String,
    people: json['people'] == null
        ? null
        : (json['people'] as List<dynamic>)
              .map((item) => item as String)
              .toList(),
    restorableUntil: json['restorable_until'] == null
        ? null
        : json['restorable_until'] as String,
    seenBy: CalendarSeenBy.fromJson(json['seen_by'] as String),
    subscription: json['subscription'] == null
        ? null
        : SubscriptionInfo.fromJson(
            json['subscription'] as Map<String, dynamic>,
          ),
  );

  final bool? birthdays;
  final CalendarColour? calendarColour;
  final bool canChange;
  final bool? canTakeOver;
  final CalendarColour colour;
  final int events;
  final bool hidden;
  final String id;
  final CalendarKind kind;
  final String name;
  final String? owner;
  final List<String>? people;
  final String? restorableUntil;
  final CalendarSeenBy seenBy;
  final SubscriptionInfo? subscription;
  Map<String, dynamic> toJson() => {
    if (birthdays != null) 'birthdays': birthdays!,
    if (calendarColour != null) 'calendar_colour': calendarColour!.toJson(),
    'can_change': canChange,
    if (canTakeOver != null) 'can_take_over': canTakeOver!,
    'colour': colour.toJson(),
    'events': events,
    'hidden': hidden,
    'id': id,
    'kind': kind.toJson(),
    'name': name,
    if (owner != null) 'owner': owner!,
    if (people != null) 'people': people!.map((item) => item).toList(),
    if (restorableUntil != null) 'restorable_until': restorableUntil!,
    'seen_by': seenBy.toJson(),
    if (subscription != null) 'subscription': subscription!.toJson(),
  };
}

/// Who a calendar is for.
enum CalendarKind {
  shared('shared'),
  private('private'),
  added('added');

  const CalendarKind(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static CalendarKind fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown CalendarKind: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

class CalendarListing {
  const CalendarListing({required this.ids});

  factory CalendarListing.fromJson(Map<String, dynamic> json) =>
      CalendarListing(
        ids: (json['ids'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
      );

  final List<String> ids;
  Map<String, dynamic> toJson() => {'ids': ids.map((item) => item).toList()};
}

/// When an event starts or ends: `date` for an all-day event, else `date_time` with the
/// time zone whose clocks show it.
class CalendarMoment {
  const CalendarMoment({this.date, this.dateTime, this.timeZone});

  factory CalendarMoment.fromJson(Map<String, dynamic> json) => CalendarMoment(
    date: json['date'] == null ? null : json['date'] as String,
    dateTime: json['date_time'] == null ? null : json['date_time'] as String,
    timeZone: json['time_zone'] == null ? null : json['time_zone'] as String,
  );

  final String? date;
  final String? dateTime;
  final String? timeZone;
  Map<String, dynamic> toJson() => {
    if (date != null) 'date': date!,
    if (dateTime != null) 'date_time': dateTime!,
    if (timeZone != null) 'time_zone': timeZone!,
  };
}

/// Where an event goes.
class CalendarMove {
  const CalendarMove({required this.calendar});

  factory CalendarMove.fromJson(Map<String, dynamic> json) =>
      CalendarMove(calendar: json['calendar'] as String);

  final String calendar;
  Map<String, dynamic> toJson() => {'calendar': calendar};
}

/// An event in its new calendar. Its old ID names nothing any more.
class CalendarMovedEvent {
  const CalendarMovedEvent({
    required this.calendar,
    required this.etag,
    required this.id,
  });

  factory CalendarMovedEvent.fromJson(Map<String, dynamic> json) =>
      CalendarMovedEvent(
        calendar: json['calendar'] as String,
        etag: json['etag'] as String,
        id: json['id'] as String,
      );

  final String calendar;
  final String etag;
  final String id;
  Map<String, dynamic> toJson() => {
    'calendar': calendar,
    'etag': etag,
    'id': id,
  };
}

/// One day on which an event happens, or a birthday.
class CalendarOccurrence {
  const CalendarOccurrence({
    required this.allDay,
    this.birthday,
    required this.calendar,
    this.cancelled,
    required this.changed,
    required this.end,
    required this.etag,
    required this.first,
    required this.id,
    required this.place,
    required this.recurrenceId,
    required this.repeats,
    required this.start,
    required this.title,
    required this.tooOften,
  });

  factory CalendarOccurrence.fromJson(Map<String, dynamic> json) =>
      CalendarOccurrence(
        allDay: json['all_day'] as bool,
        birthday: json['birthday'] == null
            ? null
            : CalendarBirthday.fromJson(
                json['birthday'] as Map<String, dynamic>,
              ),
        calendar: json['calendar'] as String,
        cancelled: json['cancelled'] == null ? null : json['cancelled'] as bool,
        changed: json['changed'] as bool,
        end: json['end'] as String,
        etag: json['etag'] as String,
        first: json['first'] as bool,
        id: json['id'] as String,
        place: json['place'] == null ? null : json['place'] as String,
        recurrenceId: json['recurrence_id'] == null
            ? null
            : json['recurrence_id'] as String,
        repeats: json['repeats'] as bool,
        start: json['start'] as String,
        title: json['title'] as String,
        tooOften: json['too_often'] as bool,
      );

  final bool allDay;
  final CalendarBirthday? birthday;
  final String calendar;
  final bool? cancelled;
  final bool changed;
  final String end;
  final String etag;
  final bool first;
  final String id;
  final String? place;
  final String? recurrenceId;
  final bool repeats;
  final String start;
  final String title;
  final bool tooOften;
  Map<String, dynamic> toJson() => {
    'all_day': allDay,
    if (birthday != null) 'birthday': birthday!.toJson(),
    'calendar': calendar,
    if (cancelled != null) 'cancelled': cancelled!,
    'changed': changed,
    'end': end,
    'etag': etag,
    'first': first,
    'id': id,
    'place': place,
    'recurrence_id': recurrenceId,
    'repeats': repeats,
    'start': start,
    'title': title,
    'too_often': tooOften,
  };
}

/// The days in a time range, in order of start.
class CalendarOccurrences {
  const CalendarOccurrences({
    required this.incomplete,
    required this.items,
    required this.nextCursor,
  });

  factory CalendarOccurrences.fromJson(Map<String, dynamic> json) =>
      CalendarOccurrences(
        incomplete: json['incomplete'] as bool,
        items: (json['items'] as List<dynamic>)
            .map(
              (item) =>
                  CalendarOccurrence.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final bool incomplete;
  final List<CalendarOccurrence> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'incomplete': incomplete,
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

/// When phones and computers that have the calendar ring for an event. Stube itself does not.
class CalendarReminder {
  const CalendarReminder({this.id, this.minutesBeforeStart});

  factory CalendarReminder.fromJson(Map<String, dynamic> json) =>
      CalendarReminder(
        id: json['id'] == null ? null : json['id'] as int,
        minutesBeforeStart: json['minutes_before_start'] == null
            ? null
            : json['minutes_before_start'] as int,
      );

  final int? id;
  final int? minutesBeforeStart;
  Map<String, dynamic> toJson() => {
    if (id != null) 'id': id!,
    if (minutesBeforeStart != null) 'minutes_before_start': minutesBeforeStart!,
  };
}

/// How an event repeats. Without `until` and `count` it goes on.
class CalendarRepeat {
  const CalendarRepeat({
    this.count,
    required this.frequency,
    this.interval,
    this.until,
    this.weekdays,
  });

  factory CalendarRepeat.fromJson(Map<String, dynamic> json) => CalendarRepeat(
    count: json['count'] == null ? null : json['count'] as int,
    frequency: CalendarFrequency.fromJson(json['frequency'] as String),
    interval: json['interval'] == null ? null : json['interval'] as int,
    until: json['until'] == null ? null : json['until'] as String,
    weekdays: json['weekdays'] == null
        ? null
        : (json['weekdays'] as List<dynamic>)
              .map((item) => CalendarWeekday.fromJson(item as String))
              .toList(),
  );

  final int? count;
  final CalendarFrequency frequency;
  final int? interval;
  final String? until;
  final List<CalendarWeekday>? weekdays;
  Map<String, dynamic> toJson() => {
    if (count != null) 'count': count!,
    'frequency': frequency.toJson(),
    if (interval != null) 'interval': interval!,
    if (until != null) 'until': until!,
    if (weekdays != null)
      'weekdays': weekdays!.map((item) => item.toJson()).toList(),
  };
}

/// An event after it was restored.
class CalendarRestoredEvent {
  const CalendarRestoredEvent({
    required this.calendar,
    required this.etag,
    required this.event,
    required this.hasReminder,
    required this.ical,
    required this.id,
  });

  factory CalendarRestoredEvent.fromJson(Map<String, dynamic> json) =>
      CalendarRestoredEvent(
        calendar: json['calendar'] as String,
        etag: json['etag'] as String,
        event: json['event'] == null
            ? null
            : CalendarEventFields.fromJson(
                json['event'] as Map<String, dynamic>,
              ),
        hasReminder: json['has_reminder'] as bool,
        ical: json['ical'] as String,
        id: json['id'] as String,
      );

  final String calendar;
  final String etag;
  final CalendarEventFields? event;
  final bool hasReminder;
  final String ical;
  final String id;
  Map<String, dynamic> toJson() => {
    'calendar': calendar,
    'etag': etag,
    'event': event?.toJson(),
    'has_reminder': hasReminder,
    'ical': ical,
    'id': id,
  };
}

class CalendarRevision {
  const CalendarRevision({required this.etag});

  factory CalendarRevision.fromJson(Map<String, dynamic> json) =>
      CalendarRevision(etag: json['etag'] as String);

  final String etag;
  Map<String, dynamic> toJson() => {'etag': etag};
}

/// An event after a change.
class CalendarSavedEvent {
  const CalendarSavedEvent({
    this.ended,
    required this.etag,
    required this.event,
    required this.id,
  });

  factory CalendarSavedEvent.fromJson(
    Map<String, dynamic> json,
  ) => CalendarSavedEvent(
    ended: json['ended'] == null
        ? null
        : CalendarEndedEvent.fromJson(json['ended'] as Map<String, dynamic>),
    etag: json['etag'] as String,
    event: CalendarEventFields.fromJson(json['event'] as Map<String, dynamic>),
    id: json['id'] as String,
  );

  final CalendarEndedEvent? ended;
  final String etag;
  final CalendarEventFields event;
  final String id;
  Map<String, dynamic> toJson() => {
    if (ended != null) 'ended': ended!.toJson(),
    'etag': etag,
    'event': event.toJson(),
    'id': id,
  };
}

/// Who sees a calendar now.
enum CalendarSeenBy {
  you('you'),
  household('household'),
  people('people');

  const CalendarSeenBy(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static CalendarSeenBy fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown CalendarSeenBy: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// A day of the week.
enum CalendarWeekday {
  mo('mo'),
  tu('tu'),
  we('we'),
  th('th'),
  fr('fr'),
  sa('sa'),
  su('su');

  const CalendarWeekday(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static CalendarWeekday fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown CalendarWeekday: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// One category a person can switch.
class CategoryPreference {
  const CategoryPreference({
    required this.channels,
    required this.id,
    required this.source,
    required this.title,
  });

  factory CategoryPreference.fromJson(Map<String, dynamic> json) =>
      CategoryPreference(
        channels: PreferenceChannels.fromJson(
          json['channels'] as Map<String, dynamic>,
        ),
        id: json['id'] as String,
        source: json['source'] as String,
        title: json['title'] as String,
      );

  final PreferenceChannels channels;
  final String id;
  final String source;
  final String title;
  Map<String, dynamic> toJson() => {
    'channels': channels.toJson(),
    'id': id,
    'source': source,
    'title': title,
  };
}

/// The body of `PATCH /mounts/{id}`.
class ChangeMount {
  const ChangeMount({required this.backgroundReading});

  factory ChangeMount.fromJson(Map<String, dynamic> json) =>
      ChangeMount(backgroundReading: json['background_reading'] as bool);

  final bool backgroundReading;
  Map<String, dynamic> toJson() => {'background_reading': backgroundReading};
}

/// The body of `POST /authz/check`.
class CheckRequest {
  const CheckRequest({
    this.explain,
    required this.object,
    required this.permission,
    this.subject,
  });

  factory CheckRequest.fromJson(Map<String, dynamic> json) => CheckRequest(
    explain: json['explain'] == null ? null : json['explain'] as bool,
    object: json['object'] as String,
    permission: json['permission'] as String,
    subject: json['subject'] == null ? null : json['subject'] as String,
  );

  final bool? explain;
  final String object;
  final String permission;
  final String? subject;
  Map<String, dynamic> toJson() => {
    if (explain != null) 'explain': explain!,
    'object': object,
    'permission': permission,
    if (subject != null) 'subject': subject!,
  };
}

/// The answer to `POST /authz/check`.
class CheckResponse {
  const CheckResponse({required this.allowed, this.tree});

  factory CheckResponse.fromJson(Map<String, dynamic> json) => CheckResponse(
    allowed: json['allowed'] as bool,
    tree: json['tree'] == null
        ? null
        : (json['tree'] as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
  );

  final bool allowed;
  final Map<String, Object?>? tree;
  Map<String, dynamic> toJson() => {
    'allowed': allowed,
    if (tree != null) 'tree': tree!.map((key, item) => MapEntry(key, item)),
  };
}

class ChorePage {
  const ChorePage({required this.items, required this.nextCursor});

  factory ChorePage.fromJson(Map<String, dynamic> json) => ChorePage(
    items: (json['items'] as List<dynamic>)
        .map((item) => WeeklyChore.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<WeeklyChore> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

class ClearCompletedTasks {
  const ClearCompletedTasks({this.listId});

  factory ClearCompletedTasks.fromJson(Map<String, dynamic> json) =>
      ClearCompletedTasks(
        listId: json['list_id'] == null ? null : json['list_id'] as String,
      );

  final String? listId;
  Map<String, dynamic> toJson() => {if (listId != null) 'list_id': listId!};
}

/// A module's client surface; one per module.
class ClientSurface {
  const ClientSurface({
    this.apps,
    this.dynamicApps,
    this.nav,
    required this.openWith,
    required this.routes,
    required this.shareTargets,
  });

  factory ClientSurface.fromJson(Map<String, dynamic> json) => ClientSurface(
    apps: json['apps'] == null
        ? null
        : (json['apps'] as List<dynamic>)
              .map((item) => AppEntry.fromJson(item as Map<String, dynamic>))
              .toList(),
    dynamicApps: json['dynamic_apps'] == null
        ? null
        : json['dynamic_apps'] as bool,
    nav: json['nav'] == null
        ? null
        : NavEntry.fromJson(json['nav'] as Map<String, dynamic>),
    openWith: (json['open_with'] as List<dynamic>)
        .map((item) => MimeRoute.fromJson(item as Map<String, dynamic>))
        .toList(),
    routes: (json['routes'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    shareTargets: (json['share_targets'] as List<dynamic>)
        .map((item) => MimeRoute.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<AppEntry>? apps;
  final bool? dynamicApps;
  final NavEntry? nav;
  final List<MimeRoute> openWith;
  final List<String> routes;
  final List<MimeRoute> shareTargets;
  Map<String, dynamic> toJson() => {
    if (apps != null) 'apps': apps!.map((item) => item.toJson()).toList(),
    if (dynamicApps != null) 'dynamic_apps': dynamicApps!,
    if (nav != null) 'nav': nav!.toJson(),
    'open_with': openWith.map((item) => item.toJson()).toList(),
    'routes': routes.map((item) => item).toList(),
    'share_targets': shareTargets.map((item) => item.toJson()).toList(),
  };
}

class CompleteChore {
  const CompleteChore({required this.dueOn, required this.takeOver});

  factory CompleteChore.fromJson(Map<String, dynamic> json) => CompleteChore(
    dueOn: json['due_on'] as String,
    takeOver: json['take_over'] as bool,
  );

  final String dueOn;
  final bool takeOver;
  Map<String, dynamic> toJson() => {'due_on': dueOn, 'take_over': takeOver};
}

/// A postal address. A part that is not there is empty.
class ContactAddress {
  const ContactAddress({
    required this.city,
    required this.country,
    required this.extended,
    required this.id,
    this.label,
    required this.poBox,
    required this.postalCode,
    required this.readable,
    required this.region,
    required this.street,
  });

  factory ContactAddress.fromJson(Map<String, dynamic> json) => ContactAddress(
    city: json['city'] as String,
    country: json['country'] as String,
    extended: json['extended'] as String,
    id: json['id'] as int,
    label: json['label'] == null ? null : json['label'] as String,
    poBox: json['po_box'] as String,
    postalCode: json['postal_code'] as String,
    readable: json['readable'] as bool,
    region: json['region'] as String,
    street: json['street'] as String,
  );

  final String city;
  final String country;
  final String extended;
  final int id;
  final String? label;
  final String poBox;
  final String postalCode;
  final bool readable;
  final String region;
  final String street;
  Map<String, dynamic> toJson() => {
    'city': city,
    'country': country,
    'extended': extended,
    'id': id,
    if (label != null) 'label': label!,
    'po_box': poBox,
    'postal_code': postalCode,
    'readable': readable,
    'region': region,
    'street': street,
  };
}

/// A postal address in a change. A part that is left out stays as it is, and an empty one
/// is cleared.
class ContactAddressChange {
  const ContactAddressChange({
    this.city,
    this.country,
    this.extended,
    this.id,
    this.label,
    this.poBox,
    this.postalCode,
    this.region,
    this.street,
  });

  factory ContactAddressChange.fromJson(Map<String, dynamic> json) =>
      ContactAddressChange(
        city: json['city'] == null ? null : json['city'] as String,
        country: json['country'] == null ? null : json['country'] as String,
        extended: json['extended'] == null ? null : json['extended'] as String,
        id: json['id'] == null ? null : json['id'] as int,
        label: json['label'] == null ? null : json['label'] as String,
        poBox: json['po_box'] == null ? null : json['po_box'] as String,
        postalCode: json['postal_code'] == null
            ? null
            : json['postal_code'] as String,
        region: json['region'] == null ? null : json['region'] as String,
        street: json['street'] == null ? null : json['street'] as String,
      );

  final String? city;
  final String? country;
  final String? extended;
  final int? id;
  final String? label;
  final String? poBox;
  final String? postalCode;
  final String? region;
  final String? street;
  Map<String, dynamic> toJson() => {
    if (city != null) 'city': city!,
    if (country != null) 'country': country!,
    if (extended != null) 'extended': extended!,
    if (id != null) 'id': id!,
    if (label != null) 'label': label!,
    if (poBox != null) 'po_box': poBox!,
    if (postalCode != null) 'postal_code': postalCode!,
    if (region != null) 'region': region!,
    if (street != null) 'street': street!,
  };
}

/// An address book that the caller can read.
class ContactBook {
  const ContactBook({
    required this.canChange,
    this.canTakeOver,
    required this.contacts,
    required this.id,
    required this.kind,
    required this.name,
    this.owner,
    this.people,
    this.restorableUntil,
    required this.seenBy,
  });

  factory ContactBook.fromJson(Map<String, dynamic> json) => ContactBook(
    canChange: json['can_change'] as bool,
    canTakeOver: json['can_take_over'] == null
        ? null
        : json['can_take_over'] as bool,
    contacts: json['contacts'] as int,
    id: json['id'] as String,
    kind: ContactBookKind.fromJson(json['kind'] as String),
    name: json['name'] as String,
    owner: json['owner'] == null ? null : json['owner'] as String,
    people: json['people'] == null
        ? null
        : (json['people'] as List<dynamic>)
              .map((item) => item as String)
              .toList(),
    restorableUntil: json['restorable_until'] == null
        ? null
        : json['restorable_until'] as String,
    seenBy: ContactBookSeenBy.fromJson(json['seen_by'] as String),
  );

  final bool canChange;
  final bool? canTakeOver;
  final int contacts;
  final String id;
  final ContactBookKind kind;
  final String name;
  final String? owner;
  final List<String>? people;
  final String? restorableUntil;
  final ContactBookSeenBy seenBy;
  Map<String, dynamic> toJson() => {
    'can_change': canChange,
    if (canTakeOver != null) 'can_take_over': canTakeOver!,
    'contacts': contacts,
    'id': id,
    'kind': kind.toJson(),
    'name': name,
    if (owner != null) 'owner': owner!,
    if (people != null) 'people': people!.map((item) => item).toList(),
    if (restorableUntil != null) 'restorable_until': restorableUntil!,
    'seen_by': seenBy.toJson(),
  };
}

/// Who an address book is for.
enum ContactBookKind {
  shared('shared'),
  private('private'),
  added('added');

  const ContactBookKind(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static ContactBookKind fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown ContactBookKind: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// What an added address book is called.
class ContactBookName {
  const ContactBookName({required this.name});

  factory ContactBookName.fromJson(Map<String, dynamic> json) =>
      ContactBookName(name: json['name'] as String);

  final String name;
  Map<String, dynamic> toJson() => {'name': name};
}

/// Who sees an address book now.
enum ContactBookSeenBy {
  you('you'),
  household('household'),
  people('people');

  const ContactBookSeenBy(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static ContactBookSeenBy fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown ContactBookSeenBy: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// The address books that the caller can read.
class ContactBooks {
  const ContactBooks({required this.items});

  factory ContactBooks.fromJson(Map<String, dynamic> json) => ContactBooks(
    items: (json['items'] as List<dynamic>)
        .map((item) => ContactBook.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<ContactBook> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// A whole contact in one revision.
class ContactCard {
  const ContactCard({
    required this.book,
    required this.contact,
    required this.href,
    required this.revision,
    this.etag,
  });

  factory ContactCard.fromJson(Map<String, dynamic> json) => ContactCard(
    book: json['book'] as String,
    contact: ContactFields.fromJson(json['contact'] as Map<String, dynamic>),
    href: json['href'] as String,
    revision: json['revision'] as String,
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final String book;
  final ContactFields contact;
  final String href;
  final String revision;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'book': book,
    'contact': contact.toJson(),
    'href': href,
    'revision': revision,
  };
}

/// The fields to change. A field that is left out stays exactly as it is saved, and an empty
/// or null one is cleared. A list replaces the whole list: an entry with its `id` stays, one
/// without is added, and one that is not listed is removed.
class ContactChange {
  const ContactChange({
    this.addresses,
    this.birthday,
    this.company,
    this.emails,
    this.firstName,
    this.jobTitle,
    this.lastName,
    this.middleName,
    this.name,
    this.notes,
    this.phones,
    this.photo,
    this.prefix,
    this.suffix,
  });

  factory ContactChange.fromJson(Map<String, dynamic> json) => ContactChange(
    addresses: json['addresses'] == null
        ? null
        : (json['addresses'] as List<dynamic>)
              .map(
                (item) =>
                    ContactAddressChange.fromJson(item as Map<String, dynamic>),
              )
              .toList(),
    birthday: json.containsKey('birthday')
        ? (json['birthday'] == null
              ? const Patch.clear()
              : Patch.set(json['birthday'] as String))
        : null,
    company: json.containsKey('company')
        ? (json['company'] == null
              ? const Patch.clear()
              : Patch.set(json['company'] as String))
        : null,
    emails: json['emails'] == null
        ? null
        : (json['emails'] as List<dynamic>)
              .map(
                (item) =>
                    ContactEntryChange.fromJson(item as Map<String, dynamic>),
              )
              .toList(),
    firstName: json.containsKey('first_name')
        ? (json['first_name'] == null
              ? const Patch.clear()
              : Patch.set(json['first_name'] as String))
        : null,
    jobTitle: json.containsKey('job_title')
        ? (json['job_title'] == null
              ? const Patch.clear()
              : Patch.set(json['job_title'] as String))
        : null,
    lastName: json.containsKey('last_name')
        ? (json['last_name'] == null
              ? const Patch.clear()
              : Patch.set(json['last_name'] as String))
        : null,
    middleName: json.containsKey('middle_name')
        ? (json['middle_name'] == null
              ? const Patch.clear()
              : Patch.set(json['middle_name'] as String))
        : null,
    name: json.containsKey('name')
        ? (json['name'] == null
              ? const Patch.clear()
              : Patch.set(json['name'] as String))
        : null,
    notes: json.containsKey('notes')
        ? (json['notes'] == null
              ? const Patch.clear()
              : Patch.set(json['notes'] as String))
        : null,
    phones: json['phones'] == null
        ? null
        : (json['phones'] as List<dynamic>)
              .map(
                (item) =>
                    ContactEntryChange.fromJson(item as Map<String, dynamic>),
              )
              .toList(),
    photo: json.containsKey('photo')
        ? (json['photo'] == null
              ? const Patch.clear()
              : Patch.set(json['photo'] as String))
        : null,
    prefix: json.containsKey('prefix')
        ? (json['prefix'] == null
              ? const Patch.clear()
              : Patch.set(json['prefix'] as String))
        : null,
    suffix: json.containsKey('suffix')
        ? (json['suffix'] == null
              ? const Patch.clear()
              : Patch.set(json['suffix'] as String))
        : null,
  );

  final List<ContactAddressChange>? addresses;
  final Patch<String>? birthday;
  final Patch<String>? company;
  final List<ContactEntryChange>? emails;
  final Patch<String>? firstName;
  final Patch<String>? jobTitle;
  final Patch<String>? lastName;
  final Patch<String>? middleName;
  final Patch<String>? name;
  final Patch<String>? notes;
  final List<ContactEntryChange>? phones;
  final Patch<String>? photo;
  final Patch<String>? prefix;
  final Patch<String>? suffix;
  Map<String, dynamic> toJson() => {
    if (addresses != null)
      'addresses': addresses!.map((item) => item.toJson()).toList(),
    if (birthday != null)
      'birthday': switch (birthday!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (company != null)
      'company': switch (company!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (emails != null) 'emails': emails!.map((item) => item.toJson()).toList(),
    if (firstName != null)
      'first_name': switch (firstName!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (jobTitle != null)
      'job_title': switch (jobTitle!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (lastName != null)
      'last_name': switch (lastName!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (middleName != null)
      'middle_name': switch (middleName!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (name != null)
      'name': switch (name!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (notes != null)
      'notes': switch (notes!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (phones != null) 'phones': phones!.map((item) => item.toJson()).toList(),
    if (photo != null)
      'photo': switch (photo!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (prefix != null)
      'prefix': switch (prefix!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (suffix != null)
      'suffix': switch (suffix!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
  };
}

/// A new contact with at least a name, a company, an email address or a number. No entry has an id.
class ContactCreate {
  const ContactCreate({
    this.addresses,
    this.birthday,
    required this.book,
    this.company,
    this.emails,
    this.firstName,
    this.jobTitle,
    this.lastName,
    this.middleName,
    this.name,
    this.notes,
    this.phone,
    this.phones,
    this.photo,
    this.prefix,
    this.suffix,
  });

  factory ContactCreate.fromJson(Map<String, dynamic> json) => ContactCreate(
    addresses: json['addresses'] == null
        ? null
        : (json['addresses'] as List<dynamic>)
              .map(
                (item) =>
                    ContactAddressChange.fromJson(item as Map<String, dynamic>),
              )
              .toList(),
    birthday: json['birthday'] == null ? null : json['birthday'] as String,
    book: json['book'] as String,
    company: json['company'] == null ? null : json['company'] as String,
    emails: json['emails'] == null
        ? null
        : (json['emails'] as List<dynamic>)
              .map(
                (item) =>
                    ContactEntryChange.fromJson(item as Map<String, dynamic>),
              )
              .toList(),
    firstName: json['first_name'] == null ? null : json['first_name'] as String,
    jobTitle: json['job_title'] == null ? null : json['job_title'] as String,
    lastName: json['last_name'] == null ? null : json['last_name'] as String,
    middleName: json['middle_name'] == null
        ? null
        : json['middle_name'] as String,
    name: json['name'] == null ? null : json['name'] as String,
    notes: json['notes'] == null ? null : json['notes'] as String,
    phone: json['phone'] == null ? null : json['phone'] as String,
    phones: json['phones'] == null
        ? null
        : (json['phones'] as List<dynamic>)
              .map(
                (item) =>
                    ContactEntryChange.fromJson(item as Map<String, dynamic>),
              )
              .toList(),
    photo: json['photo'] == null ? null : json['photo'] as String,
    prefix: json['prefix'] == null ? null : json['prefix'] as String,
    suffix: json['suffix'] == null ? null : json['suffix'] as String,
  );

  final List<ContactAddressChange>? addresses;
  final String? birthday;
  final String book;
  final String? company;
  final List<ContactEntryChange>? emails;
  final String? firstName;
  final String? jobTitle;
  final String? lastName;
  final String? middleName;
  final String? name;
  final String? notes;
  final String? phone;
  final List<ContactEntryChange>? phones;
  final String? photo;
  final String? prefix;
  final String? suffix;
  Map<String, dynamic> toJson() => {
    if (addresses != null)
      'addresses': addresses!.map((item) => item.toJson()).toList(),
    if (birthday != null) 'birthday': birthday!,
    'book': book,
    if (company != null) 'company': company!,
    if (emails != null) 'emails': emails!.map((item) => item.toJson()).toList(),
    if (firstName != null) 'first_name': firstName!,
    if (jobTitle != null) 'job_title': jobTitle!,
    if (lastName != null) 'last_name': lastName!,
    if (middleName != null) 'middle_name': middleName!,
    if (name != null) 'name': name!,
    if (notes != null) 'notes': notes!,
    if (phone != null) 'phone': phone!,
    if (phones != null) 'phones': phones!.map((item) => item.toJson()).toList(),
    if (photo != null) 'photo': photo!,
    if (prefix != null) 'prefix': prefix!,
    if (suffix != null) 'suffix': suffix!,
  };
}

class ContactDeletion {
  const ContactDeletion({
    required this.id,
    required this.keptAt,
    required this.name,
    required this.reason,
    required this.restorableUntil,
  });

  factory ContactDeletion.fromJson(Map<String, dynamic> json) =>
      ContactDeletion(
        id: json['id'] as String,
        keptAt: DateTime.parse(json['kept_at'] as String),
        name: json['name'] as String,
        reason: ContactDeletionReason.fromJson(json['reason'] as String),
        restorableUntil: DateTime.parse(json['restorable_until'] as String),
      );

  final String id;
  final DateTime keptAt;
  final String name;
  final ContactDeletionReason reason;
  final DateTime restorableUntil;
  Map<String, dynamic> toJson() => {
    'id': id,
    'kept_at': keptAt.toUtc().toIso8601String(),
    'name': name,
    'reason': reason.toJson(),
    'restorable_until': restorableUntil.toUtc().toIso8601String(),
  };
}

class ContactDeletionPage {
  const ContactDeletionPage({required this.items, required this.nextCursor});

  factory ContactDeletionPage.fromJson(Map<String, dynamic> json) =>
      ContactDeletionPage(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => ContactDeletion.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<ContactDeletion> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

/// deleted when the contact was removed, replaced for an earlier version.
enum ContactDeletionReason {
  deleted('deleted'),
  replaced('replaced');

  const ContactDeletionReason(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static ContactDeletionReason fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () =>
        throw FormatException('Unknown ContactDeletionReason: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// A phone number or an email address.
class ContactEntry {
  const ContactEntry({
    required this.id,
    this.label,
    required this.readable,
    required this.value,
  });

  factory ContactEntry.fromJson(Map<String, dynamic> json) => ContactEntry(
    id: json['id'] as int,
    label: json['label'] == null ? null : json['label'] as String,
    readable: json['readable'] as bool,
    value: json['value'] as String,
  );

  final int id;
  final String? label;
  final bool readable;
  final String value;
  Map<String, dynamic> toJson() => {
    'id': id,
    if (label != null) 'label': label!,
    'readable': readable,
    'value': value,
  };
}

/// A phone number or an email address in a change.
class ContactEntryChange {
  const ContactEntryChange({this.id, this.label, this.value});

  factory ContactEntryChange.fromJson(Map<String, dynamic> json) =>
      ContactEntryChange(
        id: json['id'] == null ? null : json['id'] as int,
        label: json['label'] == null ? null : json['label'] as String,
        value: json['value'] == null ? null : json['value'] as String,
      );

  final int? id;
  final String? label;
  final String? value;
  Map<String, dynamic> toJson() => {
    if (id != null) 'id': id!,
    if (label != null) 'label': label!,
    if (value != null) 'value': value!,
  };
}

/// Something that another app saved and Stube shows but does not change.
class ContactExtra {
  const ContactExtra({required this.kind, this.label, required this.value});

  factory ContactExtra.fromJson(Map<String, dynamic> json) => ContactExtra(
    kind: json['kind'] as String,
    label: json['label'] == null ? null : json['label'] as String,
    value: json['value'] as String,
  );

  final String kind;
  final String? label;
  final String value;
  Map<String, dynamic> toJson() => {
    'kind': kind,
    if (label != null) 'label': label!,
    'value': value,
  };
}

/// A contact as people see it.
class ContactFields {
  const ContactFields({
    required this.addresses,
    required this.birthday,
    required this.company,
    required this.emails,
    required this.extras,
    required this.firstName,
    required this.hasPhoto,
    required this.jobTitle,
    required this.lastName,
    required this.middleName,
    required this.name,
    required this.notes,
    required this.phones,
    required this.prefix,
    required this.suffix,
    required this.unreadable,
  });

  factory ContactFields.fromJson(Map<String, dynamic> json) => ContactFields(
    addresses: (json['addresses'] as List<dynamic>)
        .map((item) => ContactAddress.fromJson(item as Map<String, dynamic>))
        .toList(),
    birthday: json['birthday'] == null ? null : json['birthday'] as String,
    company: json['company'] == null ? null : json['company'] as String,
    emails: (json['emails'] as List<dynamic>)
        .map((item) => ContactEntry.fromJson(item as Map<String, dynamic>))
        .toList(),
    extras: (json['extras'] as List<dynamic>)
        .map((item) => ContactExtra.fromJson(item as Map<String, dynamic>))
        .toList(),
    firstName: json['first_name'] as String,
    hasPhoto: json['has_photo'] as bool,
    jobTitle: json['job_title'] == null ? null : json['job_title'] as String,
    lastName: json['last_name'] as String,
    middleName: json['middle_name'] as String,
    name: json['name'] as String,
    notes: json['notes'] == null ? null : json['notes'] as String,
    phones: (json['phones'] as List<dynamic>)
        .map((item) => ContactEntry.fromJson(item as Map<String, dynamic>))
        .toList(),
    prefix: json['prefix'] as String,
    suffix: json['suffix'] as String,
    unreadable: (json['unreadable'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
  );

  final List<ContactAddress> addresses;
  final String? birthday;
  final String? company;
  final List<ContactEntry> emails;
  final List<ContactExtra> extras;
  final String firstName;
  final bool hasPhoto;
  final String? jobTitle;
  final String lastName;
  final String middleName;
  final String name;
  final String? notes;
  final List<ContactEntry> phones;
  final String prefix;
  final String suffix;
  final List<String> unreadable;
  Map<String, dynamic> toJson() => {
    'addresses': addresses.map((item) => item.toJson()).toList(),
    'birthday': birthday,
    'company': company,
    'emails': emails.map((item) => item.toJson()).toList(),
    'extras': extras.map((item) => item.toJson()).toList(),
    'first_name': firstName,
    'has_photo': hasPhoto,
    'job_title': jobTitle,
    'last_name': lastName,
    'middle_name': middleName,
    'name': name,
    'notes': notes,
    'phones': phones.map((item) => item.toJson()).toList(),
    'prefix': prefix,
    'suffix': suffix,
    'unreadable': unreadable.map((item) => item).toList(),
  };
}

/// What an import did, or in a preview would do.
class ContactImport {
  const ContactImport({
    required this.book,
    required this.counts,
    required this.different,
    required this.dryRun,
    required this.filled,
    required this.leftOut,
  });

  factory ContactImport.fromJson(Map<String, dynamic> json) => ContactImport(
    book: json['book'] as String,
    counts: ContactImportCounts.fromJson(
      json['counts'] as Map<String, dynamic>,
    ),
    different: (json['different'] as List<dynamic>)
        .map((item) => ContactImportNote.fromJson(item as Map<String, dynamic>))
        .toList(),
    dryRun: json['dry_run'] as bool,
    filled: (json['filled'] as List<dynamic>)
        .map((item) => ContactImportNote.fromJson(item as Map<String, dynamic>))
        .toList(),
    leftOut: (json['left_out'] as List<dynamic>)
        .map((item) => ContactImportNote.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final String book;
  final ContactImportCounts counts;
  final List<ContactImportNote> different;
  final bool dryRun;
  final List<ContactImportNote> filled;
  final List<ContactImportNote> leftOut;
  Map<String, dynamic> toJson() => {
    'book': book,
    'counts': counts.toJson(),
    'different': different.map((item) => item.toJson()).toList(),
    'dry_run': dryRun,
    'filled': filled.map((item) => item.toJson()).toList(),
    'left_out': leftOut.map((item) => item.toJson()).toList(),
  };
}

/// How many contacts of the file each thing happened to, or would happen to in a preview.
class ContactImportCounts {
  const ContactImportCounts({
    required this.added,
    required this.converted,
    required this.filled,
    required this.kept,
    required this.leftOut,
    required this.replaced,
    required this.unchanged,
  });

  factory ContactImportCounts.fromJson(Map<String, dynamic> json) =>
      ContactImportCounts(
        added: json['added'] as int,
        converted: json['converted'] as int,
        filled: json['filled'] as int,
        kept: json['kept'] as int,
        leftOut: json['left_out'] as int,
        replaced: json['replaced'] as int,
        unchanged: json['unchanged'] as int,
      );

  final int added;
  final int converted;
  final int filled;
  final int kept;
  final int leftOut;
  final int replaced;
  final int unchanged;
  Map<String, dynamic> toJson() => {
    'added': added,
    'converted': converted,
    'filled': filled,
    'kept': kept,
    'left_out': leftOut,
    'replaced': replaced,
    'unchanged': unchanged,
  };
}

/// One contact of the file.
class ContactImportNote {
  const ContactImportNote({
    required this.line,
    required this.name,
    required this.reason,
  });

  factory ContactImportNote.fromJson(Map<String, dynamic> json) =>
      ContactImportNote(
        line: json['line'] as int,
        name: json['name'] as String,
        reason: ContactImportReason.fromJson(json['reason'] as String),
      );

  final int line;
  final String name;
  final ContactImportReason reason;
  Map<String, dynamic> toJson() => {
    'line': line,
    'name': name,
    'reason': reason.toJson(),
  };
}

/// Why a contact of the file is named in the report.
enum ContactImportReason {
  tooLarge('too_large'),
  tooManyLines('too_many_lines'),
  unfinished('unfinished'),
  nested('nested'),
  version('version'),
  characters('characters'),
  noName('no_name'),
  unreadable('unreadable'),
  repeated('repeated'),
  fromName('from_name'),
  fromCompany('from_company'),
  fromEmail('from_email'),
  fromPhone('from_phone'),
  different('different');

  const ContactImportReason(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static ContactImportReason fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown ContactImportReason: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// Where a contact goes.
class ContactMove {
  const ContactMove({required this.to});

  factory ContactMove.fromJson(Map<String, dynamic> json) =>
      ContactMove(to: json['to'] as String);

  final String to;
  Map<String, dynamic> toJson() => {'to': to};
}

/// A contact in its new address book. Its old name names nothing any more.
class ContactMoved {
  const ContactMoved({
    required this.book,
    required this.href,
    required this.revision,
    this.etag,
  });

  factory ContactMoved.fromJson(Map<String, dynamic> json) => ContactMoved(
    book: json['book'] as String,
    href: json['href'] as String,
    revision: json['revision'] as String,
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final String book;
  final String href;
  final String revision;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'book': book,
    'href': href,
    'revision': revision,
  };
}

/// The body of `POST /exports`.
class CreateExport {
  const CreateExport({required this.scope});

  factory CreateExport.fromJson(Map<String, dynamic> json) =>
      CreateExport(scope: ExportScope.fromJson(json['scope'] as String));

  final ExportScope scope;
  Map<String, dynamic> toJson() => {'scope': scope.toJson()};
}

class CreateTaskList {
  const CreateTaskList({this.kind, required this.name});

  factory CreateTaskList.fromJson(Map<String, dynamic> json) => CreateTaskList(
    kind: json['kind'] == null
        ? null
        : NewTaskListKind.fromJson(json['kind'] as String),
    name: json['name'] as String,
  );

  final NewTaskListKind? kind;
  final String name;
  Map<String, dynamic> toJson() => {
    if (kind != null) 'kind': kind!.toJson(),
    'name': name,
  };
}

class CreatedAppPassword {
  const CreatedAppPassword({
    required this.createdAt,
    required this.householdId,
    required this.id,
    required this.lastUsedAt,
    required this.name,
    required this.password,
    required this.prefix,
    required this.scopes,
  });

  factory CreatedAppPassword.fromJson(Map<String, dynamic> json) =>
      CreatedAppPassword(
        createdAt: json['created_at'] as String,
        householdId: json['household_id'] as String,
        id: json['id'] as String,
        lastUsedAt: json['last_used_at'] == null
            ? null
            : json['last_used_at'] as String,
        name: json['name'] as String,
        password: json['password'] as String,
        prefix: json['prefix'] as String,
        scopes: (json['scopes'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
      );

  final String createdAt;
  final String householdId;
  final String id;
  final String? lastUsedAt;
  final String name;
  final String password;
  final String prefix;
  final List<String> scopes;
  Map<String, dynamic> toJson() => {
    'created_at': createdAt,
    'household_id': householdId,
    'id': id,
    'last_used_at': lastUsedAt,
    'name': name,
    'password': password,
    'prefix': prefix,
    'scopes': scopes.map((item) => item).toList(),
  };
}

class CreatedDeviceSetup {
  const CreatedDeviceSetup({
    required this.expiresAt,
    required this.qrSvg,
    required this.url,
  });

  factory CreatedDeviceSetup.fromJson(Map<String, dynamic> json) =>
      CreatedDeviceSetup(
        expiresAt: json['expires_at'] as String,
        qrSvg: json['qr_svg'] as String,
        url: json['url'] as String,
      );

  final String expiresAt;
  final String qrSvg;
  final String url;
  Map<String, dynamic> toJson() => {
    'expires_at': expiresAt,
    'qr_svg': qrSvg,
    'url': url,
  };
}

class CreatedFilesProviderSignIn {
  const CreatedFilesProviderSignIn({
    required this.code,
    required this.expiresIn,
    required this.server,
  });

  factory CreatedFilesProviderSignIn.fromJson(Map<String, dynamic> json) =>
      CreatedFilesProviderSignIn(
        code: json['code'] as String,
        expiresIn: json['expires_in'] as int,
        server: json['server'] as String,
      );

  final String code;
  final int expiresIn;
  final String server;
  Map<String, dynamic> toJson() => {
    'code': code,
    'expires_in': expiresIn,
    'server': server,
  };
}

class CreatedInvitation {
  const CreatedInvitation({
    required this.createdAt,
    required this.expiresAt,
    required this.id,
    required this.maxUses,
    required this.role,
    required this.url,
    required this.uses,
  });

  factory CreatedInvitation.fromJson(Map<String, dynamic> json) =>
      CreatedInvitation(
        createdAt: json['created_at'] as String,
        expiresAt: json['expires_at'] as String,
        id: json['id'] as String,
        maxUses: json['max_uses'] as int,
        role: json['role'] as String,
        url: json['url'] as String,
        uses: json['uses'] as int,
      );

  final String createdAt;
  final String expiresAt;
  final String id;
  final int maxUses;
  final String role;
  final String url;
  final int uses;
  Map<String, dynamic> toJson() => {
    'created_at': createdAt,
    'expires_at': expiresAt,
    'id': id,
    'max_uses': maxUses,
    'role': role,
    'url': url,
    'uses': uses,
  };
}

/// A link as its creation returns it: the only time the token appears.
class CreatedLink {
  const CreatedLink({
    required this.expiresAt,
    required this.hasPassword,
    required this.id,
    required this.object,
    required this.role,
    required this.token,
    required this.url,
  });

  factory CreatedLink.fromJson(Map<String, dynamic> json) => CreatedLink(
    expiresAt: json['expires_at'] as String,
    hasPassword: json['has_password'] as bool,
    id: json['id'] as String,
    object: ObjectDto.fromJson(json['object'] as Map<String, dynamic>),
    role: json['role'] as String,
    token: json['token'] as String,
    url: json['url'] as String,
  );

  final String expiresAt;
  final bool hasPassword;
  final String id;
  final ObjectDto object;
  final String role;
  final String token;
  final String url;
  Map<String, dynamic> toJson() => {
    'expires_at': expiresAt,
    'has_password': hasPassword,
    'id': id,
    'object': object.toJson(),
    'role': role,
    'token': token,
    'url': url,
  };
}

class CreatedPersonalAccessToken {
  const CreatedPersonalAccessToken({
    required this.expiresAt,
    required this.householdId,
    required this.id,
    required this.name,
    required this.prefix,
    required this.scopes,
    required this.token,
  });

  factory CreatedPersonalAccessToken.fromJson(Map<String, dynamic> json) =>
      CreatedPersonalAccessToken(
        expiresAt: json['expires_at'] as String,
        householdId: json['household_id'] as String,
        id: json['id'] as String,
        name: json['name'] as String,
        prefix: json['prefix'] as String,
        scopes: (json['scopes'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        token: json['token'] as String,
      );

  final String expiresAt;
  final String householdId;
  final String id;
  final String name;
  final String prefix;
  final List<String> scopes;
  final String token;
  Map<String, dynamic> toJson() => {
    'expires_at': expiresAt,
    'household_id': householdId,
    'id': id,
    'name': name,
    'prefix': prefix,
    'scopes': scopes.map((item) => item).toList(),
    'token': token,
  };
}

class CreatedRecoveryLink {
  const CreatedRecoveryLink({required this.expiresAt, required this.url});

  factory CreatedRecoveryLink.fromJson(Map<String, dynamic> json) =>
      CreatedRecoveryLink(
        expiresAt: json['expires_at'] as String,
        url: json['url'] as String,
      );

  final String expiresAt;
  final String url;
  Map<String, dynamic> toJson() => {'expires_at': expiresAt, 'url': url};
}

class CreatedServiceAccount {
  const CreatedServiceAccount({
    required this.clientId,
    required this.clientSecret,
    required this.id,
  });

  factory CreatedServiceAccount.fromJson(Map<String, dynamic> json) =>
      CreatedServiceAccount(
        clientId: json['client_id'] as String,
        clientSecret: json['client_secret'] as String,
        id: json['id'] as String,
      );

  final String clientId;
  final String clientSecret;
  final String id;
  Map<String, dynamic> toJson() => {
    'client_id': clientId,
    'client_secret': clientSecret,
    'id': id,
  };
}

class CreatedWatchSignIn {
  const CreatedWatchSignIn({
    required this.code,
    required this.expiresIn,
    required this.server,
  });

  factory CreatedWatchSignIn.fromJson(Map<String, dynamic> json) =>
      CreatedWatchSignIn(
        code: json['code'] as String,
        expiresIn: json['expires_in'] as int,
        server: json['server'] as String,
      );

  final String code;
  final int expiresIn;
  final String server;
  Map<String, dynamic> toJson() => {
    'code': code,
    'expires_in': expiresIn,
    'server': server,
  };
}

class CurrentSave {
  const CurrentSave({required this.savedAt, this.savedBy, required this.size});

  factory CurrentSave.fromJson(Map<String, dynamic> json) => CurrentSave(
    savedAt: json['saved_at'] as String,
    savedBy: json['saved_by'] == null ? null : json['saved_by'] as String,
    size: json['size'] as int,
  );

  final String savedAt;
  final String? savedBy;
  final int size;
  Map<String, dynamic> toJson() => {
    'saved_at': savedAt,
    if (savedBy != null) 'saved_by': savedBy!,
    'size': size,
  };
}

class DeletedTableRow {
  const DeletedTableRow({required this.id, required this.revision, this.etag});

  factory DeletedTableRow.fromJson(Map<String, dynamic> json) =>
      DeletedTableRow(
        id: json['id'] as String,
        revision: json['revision'] as int,
        etag: json['etag'] == null ? null : json['etag'] as String,
      );

  final String id;
  final int revision;
  final String? etag;
  Map<String, dynamic> toJson() => {'id': id, 'revision': revision};
}

class DeletedTaskList {
  const DeletedTaskList({required this.id});

  factory DeletedTaskList.fromJson(Map<String, dynamic> json) =>
      DeletedTaskList(id: json['id'] as String);

  final String id;
  Map<String, dynamic> toJson() => {'id': id};
}

/// The answer of an accepted detach.
class DetachAccepted {
  const DetachAccepted({required this.job});

  factory DetachAccepted.fromJson(Map<String, dynamic> json) =>
      DetachAccepted(job: json['job'] as String);

  final String job;
  Map<String, dynamic> toJson() => {'job': job};
}

class DeviceSetupRequest {
  const DeviceSetupRequest({
    required this.apps,
    required this.name,
    this.replaces,
    this.session,
  });

  factory DeviceSetupRequest.fromJson(Map<String, dynamic> json) =>
      DeviceSetupRequest(
        apps: (json['apps'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        name: json['name'] as String,
        replaces: json['replaces'] == null
            ? null
            : (json['replaces'] as List<dynamic>)
                  .map((item) => item as String)
                  .toList(),
        session: json['session'] == null ? null : json['session'] as String,
      );

  final List<String> apps;
  final String name;
  final List<String>? replaces;
  final String? session;
  Map<String, dynamic> toJson() => {
    'apps': apps.map((item) => item).toList(),
    'name': name,
    if (replaces != null) 'replaces': replaces!.map((item) => item).toList(),
    if (session != null) 'session': session!,
  };
}

/// One disc in an album.
class Disc {
  const Disc({required this.number, this.subtitle, required this.tracks});

  factory Disc.fromJson(Map<String, dynamic> json) => Disc(
    number: json['number'] as int,
    subtitle: json['subtitle'] == null ? null : json['subtitle'] as String,
    tracks: (json['tracks'] as List<dynamic>)
        .map((item) => AlbumTrack.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final int number;
  final String? subtitle;
  final List<AlbumTrack> tracks;
  Map<String, dynamic> toJson() => {
    'number': number,
    if (subtitle != null) 'subtitle': subtitle!,
    'tracks': tracks.map((item) => item.toJson()).toList(),
  };
}

class Discovery {
  const Discovery({
    this.links,
    this.mcp,
    required this.modules,
    required this.name,
    this.publicUrl,
    this.search,
    required this.version,
  });

  factory Discovery.fromJson(Map<String, dynamic> json) => Discovery(
    links: json['links'] == null
        ? null
        : (json['links'] as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
    mcp: json['mcp'] == null
        ? null
        : (json['mcp'] as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
    modules: (json['modules'] as List<dynamic>)
        .map((item) => DiscoveryModule.fromJson(item as Map<String, dynamic>))
        .toList(),
    name: json['name'] as String,
    publicUrl: json['public_url'] == null ? null : json['public_url'] as String,
    search: json['search'] == null
        ? null
        : (json['search'] as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
    version: json['version'] as String,
  );

  final Map<String, Object?>? links;
  final Map<String, Object?>? mcp;
  final List<DiscoveryModule> modules;
  final String name;
  final String? publicUrl;
  final Map<String, Object?>? search;
  final String version;
  Map<String, dynamic> toJson() => {
    if (links != null) 'links': links!.map((key, item) => MapEntry(key, item)),
    if (mcp != null) 'mcp': mcp!.map((key, item) => MapEntry(key, item)),
    'modules': modules.map((item) => item.toJson()).toList(),
    'name': name,
    if (publicUrl != null) 'public_url': publicUrl!,
    if (search != null)
      'search': search!.map((key, item) => MapEntry(key, item)),
    'version': version,
  };
}

class DiscoveryModule {
  const DiscoveryModule({
    this.api,
    required this.id,
    this.protocols,
    required this.version,
  });

  factory DiscoveryModule.fromJson(Map<String, dynamic> json) =>
      DiscoveryModule(
        api: json['api'] == null ? null : json['api'] as String,
        id: json['id'] as String,
        protocols: json['protocols'] == null
            ? null
            : (json['protocols'] as List<dynamic>)
                  .map((item) => item as Object?)
                  .toList(),
        version: json['version'] as String,
      );

  final String? api;
  final String id;
  final List<Object?>? protocols;
  final String version;
  Map<String, dynamic> toJson() => {
    if (api != null) 'api': api!,
    'id': id,
    if (protocols != null) 'protocols': protocols!.map((item) => item).toList(),
    'version': version,
  };
}

class DueChore {
  const DueChore({
    required this.assignee,
    required this.dueOn,
    this.hasPhoneNotes,
    required this.id,
    required this.listId,
    required this.listName,
    this.repeatsOnPhone,
    this.revision,
    required this.title,
  });

  factory DueChore.fromJson(Map<String, dynamic> json) => DueChore(
    assignee: json['assignee'] == null ? null : json['assignee'] as String,
    dueOn: json['due_on'] as String,
    hasPhoneNotes: json['has_phone_notes'] == null
        ? null
        : json['has_phone_notes'] as bool,
    id: json['id'] as String,
    listId: json['list_id'] as String,
    listName: json['list_name'] as String,
    repeatsOnPhone: json['repeats_on_phone'] == null
        ? null
        : json['repeats_on_phone'] as bool,
    revision: json['revision'] == null ? null : json['revision'] as int,
    title: json['title'] as String,
  );

  final String? assignee;
  final String dueOn;
  final bool? hasPhoneNotes;
  final String id;
  final String listId;
  final String listName;
  final bool? repeatsOnPhone;
  final int? revision;
  final String title;
  Map<String, dynamic> toJson() => {
    'assignee': assignee,
    'due_on': dueOn,
    if (hasPhoneNotes != null) 'has_phone_notes': hasPhoneNotes!,
    'id': id,
    'list_id': listId,
    'list_name': listName,
    if (repeatsOnPhone != null) 'repeats_on_phone': repeatsOnPhone!,
    if (revision != null) 'revision': revision!,
    'title': title,
  };
}

class DueChorePage {
  const DueChorePage({required this.items, required this.nextCursor});

  factory DueChorePage.fromJson(Map<String, dynamic> json) => DueChorePage(
    items: (json['items'] as List<dynamic>)
        .map((item) => DueChore.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<DueChore> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

class EditChore {
  const EditChore({
    required this.assignee,
    required this.dueOn,
    required this.revision,
    required this.title,
  });

  factory EditChore.fromJson(Map<String, dynamic> json) => EditChore(
    assignee: json['assignee'] as String,
    dueOn: json['due_on'] as String,
    revision: json['revision'] as int,
    title: json['title'] as String,
  );

  final String assignee;
  final String dueOn;
  final int revision;
  final String title;
  Map<String, dynamic> toJson() => {
    'assignee': assignee,
    'due_on': dueOn,
    'revision': revision,
    'title': title,
  };
}

/// An event that can come back from one calendar.
class EventDeletion {
  const EventDeletion({
    required this.id,
    required this.keptAt,
    required this.name,
    required this.reason,
    required this.restorableUntil,
    required this.startsAt,
  });

  factory EventDeletion.fromJson(Map<String, dynamic> json) => EventDeletion(
    id: json['id'] as String,
    keptAt: json['kept_at'] as String,
    name: json['name'] as String,
    reason: json['reason'] as String,
    restorableUntil: json['restorable_until'] as String,
    startsAt: json['starts_at'] == null ? null : json['starts_at'] as String,
  );

  final String id;
  final String keptAt;
  final String name;
  final String reason;
  final String restorableUntil;
  final String? startsAt;
  Map<String, dynamic> toJson() => {
    'id': id,
    'kept_at': keptAt,
    'name': name,
    'reason': reason,
    'restorable_until': restorableUntil,
    'starts_at': startsAt,
  };
}

/// One page of deleted events.
class EventDeletionPage {
  const EventDeletionPage({required this.items, required this.nextCursor});

  factory EventDeletionPage.fromJson(Map<String, dynamic> json) =>
      EventDeletionPage(
        items: (json['items'] as List<dynamic>)
            .map((item) => EventDeletion.fromJson(item as Map<String, dynamic>))
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<EventDeletion> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

/// What an export covers.
enum ExportScope {
  household('household'),
  account('account');

  const ExportScope(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static ExportScope fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown ExportScope: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// What `POST` and `GET /exports/{id}` answer.
class ExportSummary {
  const ExportSummary({this.download, required this.id, required this.status});

  factory ExportSummary.fromJson(Map<String, dynamic> json) => ExportSummary(
    download: json['download'] == null ? null : json['download'] as String,
    id: json['id'] as String,
    status: json['status'] as String,
  );

  final String? download;
  final String id;
  final String status;
  Map<String, dynamic> toJson() => {
    if (download != null) 'download': download!,
    'id': id,
    'status': status,
  };
}

/// One failed-index reason and how many tracks carry it.
class FailedIndex {
  const FailedIndex({required this.code, required this.count});

  factory FailedIndex.fromJson(Map<String, dynamic> json) =>
      FailedIndex(code: json['code'] as String, count: json['count'] as int);

  final String code;
  final int count;
  Map<String, dynamic> toJson() => {'code': code, 'count': count};
}

/// The values of a file, and what is needed to change them.
class FilePaperwork {
  const FilePaperwork({
    required this.canEdit,
    required this.etag,
    this.paperwork,
    this.suggested,
  });

  factory FilePaperwork.fromJson(Map<String, dynamic> json) => FilePaperwork(
    canEdit: json['can_edit'] as bool,
    etag: json['etag'] as String,
    paperwork: json['paperwork'] == null
        ? null
        : Paperwork.fromJson(json['paperwork'] as Map<String, dynamic>),
    suggested: json['suggested'] == null
        ? null
        : Paperwork.fromJson(json['suggested'] as Map<String, dynamic>),
  );

  final bool canEdit;
  final String etag;
  final Paperwork? paperwork;
  final Paperwork? suggested;
  Map<String, dynamic> toJson() => {
    'can_edit': canEdit,
    'etag': etag,
    if (paperwork != null) 'paperwork': paperwork!.toJson(),
    if (suggested != null) 'suggested': suggested!.toJson(),
  };
}

class FileVersions {
  const FileVersions({
    required this.contentEtag,
    required this.current,
    required this.items,
    required this.keepsAll,
    this.nextCursor,
    this.previous,
    this.etag,
  });

  factory FileVersions.fromJson(Map<String, dynamic> json) => FileVersions(
    contentEtag: json['content_etag'] as String,
    current: CurrentSave.fromJson(json['current'] as Map<String, dynamic>),
    items: (json['items'] as List<dynamic>)
        .map((item) => SavedVersion.fromJson(item as Map<String, dynamic>))
        .toList(),
    keepsAll: json['keeps_all'] as bool,
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
    previous: json['previous'] == null
        ? null
        : PreviousSave.fromJson(json['previous'] as Map<String, dynamic>),
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final String contentEtag;
  final CurrentSave current;
  final List<SavedVersion> items;
  final bool keepsAll;
  final String? nextCursor;
  final PreviousSave? previous;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'content_etag': contentEtag,
    'current': current.toJson(),
    'items': items.map((item) => item.toJson()).toList(),
    'keeps_all': keepsAll,
    if (nextCursor != null) 'next_cursor': nextCursor!,
    if (previous != null) 'previous': previous!.toJson(),
  };
}

/// What changed in a space since a state: a `ChangeSet` for the API document.
class FilesChanges {
  const FilesChanges({
    required this.created,
    required this.destroyed,
    required this.hasMore,
    required this.newState,
    required this.updated,
  });

  factory FilesChanges.fromJson(Map<String, dynamic> json) => FilesChanges(
    created: (json['created'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    destroyed: (json['destroyed'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    hasMore: json['has_more'] as bool,
    newState: json['new_state'] as String,
    updated: (json['updated'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
  );

  final List<String> created;
  final List<String> destroyed;
  final bool hasMore;
  final String newState;
  final List<String> updated;
  Map<String, dynamic> toJson() => {
    'created': created.map((item) => item).toList(),
    'destroyed': destroyed.map((item) => item).toList(),
    'has_more': hasMore,
    'new_state': newState,
    'updated': updated.map((item) => item).toList(),
  };
}

/// The live entries of a folder, each number stopping at 1000.
class FilesChildCount {
  const FilesChildCount({this.hidden, required this.shown});

  factory FilesChildCount.fromJson(Map<String, dynamic> json) =>
      FilesChildCount(
        hidden: json['hidden'] == null ? null : json['hidden'] as int,
        shown: json['shown'] as int,
      );

  final int? hidden;
  final int shown;
  Map<String, dynamic> toJson() => {
    if (hidden != null) 'hidden': hidden!,
    'shown': shown,
  };
}

/// A folder's page and the space's change state at the time of the listing.
class FilesChildren {
  const FilesChildren({
    required this.items,
    required this.nextCursor,
    required this.state,
  });

  factory FilesChildren.fromJson(Map<String, dynamic> json) => FilesChildren(
    items: (json['items'] as List<dynamic>)
        .map((item) => FilesNode.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
    state: json['state'] as String,
  );

  final List<FilesNode> items;
  final String? nextCursor;
  final String state;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
    'state': state,
  };
}

class FilesCopyAccepted {
  const FilesCopyAccepted({required this.folder, required this.job});

  factory FilesCopyAccepted.fromJson(Map<String, dynamic> json) =>
      FilesCopyAccepted(
        folder: FilesNode.fromJson(json['folder'] as Map<String, dynamic>),
        job: json['job'] as String,
      );

  final FilesNode folder;
  final String job;
  Map<String, dynamic> toJson() => {'folder': folder.toJson(), 'job': job};
}

enum FilesCopyConflict {
  fail('fail'),
  rename('rename');

  const FilesCopyConflict(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static FilesCopyConflict fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown FilesCopyConflict: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

class FilesCopyRequest {
  const FilesCopyRequest({this.name, this.onConflict, required this.parent});

  factory FilesCopyRequest.fromJson(Map<String, dynamic> json) =>
      FilesCopyRequest(
        name: json['name'] == null ? null : json['name'] as String,
        onConflict: json['on_conflict'] == null
            ? null
            : FilesCopyConflict.fromJson(json['on_conflict'] as String),
        parent: json['parent'] as String,
      );

  final String? name;
  final FilesCopyConflict? onConflict;
  final String parent;
  Map<String, dynamic> toJson() => {
    if (name != null) 'name': name!,
    if (onConflict != null) 'on_conflict': onConflict!.toJson(),
    'parent': parent,
  };
}

/// One part of a document.
sealed class FilesDocumentBlock {
  const FilesDocumentBlock();

  factory FilesDocumentBlock.fromJson(Object? json) {
    if (json is! Map<String, dynamic>) {
      throw FormatException('Expected an object of FilesDocumentBlock');
    }
    final tag = json['kind'];
    return switch (tag) {
      'heading' => FilesDocumentBlockHeading.fromJson(json),
      'paragraph' => FilesDocumentBlockParagraph.fromJson(json),
      'item' => FilesDocumentBlockItem.fromJson(json),
      'table' => FilesDocumentBlockTable.fromJson(json),
      _ => throw FormatException('Unknown FilesDocumentBlock kind $tag'),
    };
  }

  /// The discriminant of this variant.
  String get kind;

  Map<String, dynamic> toJson();
}

final class FilesDocumentBlockHeading extends FilesDocumentBlock {
  const FilesDocumentBlockHeading({required this.level, required this.text});

  factory FilesDocumentBlockHeading.fromJson(Map<String, dynamic> json) =>
      FilesDocumentBlockHeading(
        level: json['level'] as int,
        text: json['text'] as String,
      );

  final int level;
  final String text;

  @override
  String get kind => 'heading';

  @override
  Map<String, dynamic> toJson() => {
    'kind': 'heading',
    'level': level,
    'text': text,
  };
}

final class FilesDocumentBlockParagraph extends FilesDocumentBlock {
  const FilesDocumentBlockParagraph({required this.text});

  factory FilesDocumentBlockParagraph.fromJson(Map<String, dynamic> json) =>
      FilesDocumentBlockParagraph(text: json['text'] as String);

  final String text;

  @override
  String get kind => 'paragraph';

  @override
  Map<String, dynamic> toJson() => {'kind': 'paragraph', 'text': text};
}

final class FilesDocumentBlockItem extends FilesDocumentBlock {
  const FilesDocumentBlockItem({required this.level, required this.text});

  factory FilesDocumentBlockItem.fromJson(Map<String, dynamic> json) =>
      FilesDocumentBlockItem(
        level: json['level'] as int,
        text: json['text'] as String,
      );

  final int level;
  final String text;

  @override
  String get kind => 'item';

  @override
  Map<String, dynamic> toJson() => {
    'kind': 'item',
    'level': level,
    'text': text,
  };
}

final class FilesDocumentBlockTable extends FilesDocumentBlock {
  const FilesDocumentBlockTable({required this.rows});

  factory FilesDocumentBlockTable.fromJson(Map<String, dynamic> json) =>
      FilesDocumentBlockTable(
        rows: (json['rows'] as List<dynamic>)
            .map(
              (item) => (item as List<dynamic>)
                  .map((item) => item as String)
                  .toList(),
            )
            .toList(),
      );

  final List<List<String>> rows;

  @override
  String get kind => 'table';

  @override
  Map<String, dynamic> toJson() => {
    'kind': 'table',
    'rows': rows.map((item) => item.map((item) => item).toList()).toList(),
  };
}

/// The text of a document. Pictures, page layout and list numbers are missing. A sheet of a
/// workbook is a heading with its name and a table; the title of a slide is a heading.
class FilesDocumentText {
  const FilesDocumentText({required this.blocks, required this.truncated});

  factory FilesDocumentText.fromJson(Map<String, dynamic> json) =>
      FilesDocumentText(
        blocks: (json['blocks'] as List<dynamic>)
            .map(
              (item) =>
                  FilesDocumentBlock.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        truncated: json['truncated'] as bool,
      );

  final List<FilesDocumentBlock> blocks;
  final bool truncated;
  Map<String, dynamic> toJson() => {
    'blocks': blocks.map((item) => item.toJson()).toList(),
    'truncated': truncated,
  };
}

/// The body of `POST /files`: a file from a completed upload.
class FilesNewFile {
  const FilesNewFile({
    required this.blob,
    this.mediaType,
    this.modifiedAt,
    required this.name,
    this.onConflict,
    required this.parent,
    this.privateHomeOnly,
    this.skipSame,
  });

  factory FilesNewFile.fromJson(Map<String, dynamic> json) => FilesNewFile(
    blob: json['blob'] as String,
    mediaType: json['media_type'] == null ? null : json['media_type'] as String,
    modifiedAt: json['modified_at'] == null
        ? null
        : DateTime.parse(json['modified_at'] as String),
    name: json['name'] as String,
    onConflict: json['on_conflict'] == null
        ? null
        : FilesOnConflict.fromJson(json['on_conflict'] as String),
    parent: json['parent'] as String,
    privateHomeOnly: json['private_home_only'] == null
        ? null
        : json['private_home_only'] as bool,
    skipSame: json['skip_same'] == null ? null : json['skip_same'] as bool,
  );

  final String blob;
  final String? mediaType;
  final DateTime? modifiedAt;
  final String name;
  final FilesOnConflict? onConflict;
  final String parent;
  final bool? privateHomeOnly;
  final bool? skipSame;
  Map<String, dynamic> toJson() => {
    'blob': blob,
    if (mediaType != null) 'media_type': mediaType!,
    if (modifiedAt != null)
      'modified_at': modifiedAt!.toUtc().toIso8601String(),
    'name': name,
    if (onConflict != null) 'on_conflict': onConflict!.toJson(),
    'parent': parent,
    if (privateHomeOnly != null) 'private_home_only': privateHomeOnly!,
    if (skipSame != null) 'skip_same': skipSame!,
  };
}

/// The body of `POST /folders`: either `{parent, name}` or `{space, path, ensure}`.
class FilesNewFolder {
  const FilesNewFolder({
    this.ensure,
    this.name,
    this.parent,
    this.path,
    this.privateHomeOnly,
    this.space,
  });

  factory FilesNewFolder.fromJson(Map<String, dynamic> json) => FilesNewFolder(
    ensure: json['ensure'] == null ? null : json['ensure'] as bool,
    name: json['name'] == null ? null : json['name'] as String,
    parent: json['parent'] == null ? null : json['parent'] as String,
    path: json['path'] == null ? null : json['path'] as String,
    privateHomeOnly: json['private_home_only'] == null
        ? null
        : json['private_home_only'] as bool,
    space: json['space'] == null ? null : json['space'] as String,
  );

  final bool? ensure;
  final String? name;
  final String? parent;
  final String? path;
  final bool? privateHomeOnly;
  final String? space;
  Map<String, dynamic> toJson() => {
    if (ensure != null) 'ensure': ensure!,
    if (name != null) 'name': name!,
    if (parent != null) 'parent': parent!,
    if (path != null) 'path': path!,
    if (privateHomeOnly != null) 'private_home_only': privateHomeOnly!,
    if (space != null) 'space': space!,
  };
}

/// The body of `POST /spaces`.
class FilesNewSpace {
  const FilesNewSpace({
    required this.audience,
    required this.name,
    required this.role,
  });

  factory FilesNewSpace.fromJson(Map<String, dynamic> json) => FilesNewSpace(
    audience: FilesSpaceAudience.fromJson(json['audience'] as String),
    name: json['name'] as String,
    role: FilesSpaceRole.fromJson(json['role'] as String),
  );

  final FilesSpaceAudience audience;
  final String name;
  final FilesSpaceRole role;
  Map<String, dynamic> toJson() => {
    'audience': audience.toJson(),
    'name': name,
    'role': role.toJson(),
  };
}

/// One folder or file as `/api/files/v1` returns it.
class FilesNode {
  const FilesNode({
    required this.available,
    required this.blake3,
    this.childCount,
    required this.contentVersion,
    required this.createdAt,
    required this.id,
    required this.kind,
    required this.mediaType,
    required this.modifiedAt,
    required this.modifiedBy,
    required this.name,
    required this.origin,
    this.paperwork,
    required this.parent,
    this.scanText,
    required this.size,
    required this.space,
    required this.version,
    this.wholeSpace,
    this.etag,
  });

  factory FilesNode.fromJson(Map<String, dynamic> json) => FilesNode(
    available: json['available'] as bool,
    blake3: json['blake3'] == null ? null : json['blake3'] as String,
    childCount: json['child_count'] == null
        ? null
        : FilesChildCount.fromJson(json['child_count'] as Map<String, dynamic>),
    contentVersion: json['content_version'] as int,
    createdAt: DateTime.parse(json['created_at'] as String),
    id: json['id'] as String,
    kind: json['kind'] as String,
    mediaType: json['media_type'] == null ? null : json['media_type'] as String,
    modifiedAt: DateTime.parse(json['modified_at'] as String),
    modifiedBy: json['modified_by'] == null
        ? null
        : json['modified_by'] as String,
    name: json['name'] as String,
    origin: json['origin'] as String,
    paperwork: json['paperwork'] == null
        ? null
        : Paperwork.fromJson(json['paperwork'] as Map<String, dynamic>),
    parent: json['parent'] == null ? null : json['parent'] as String,
    scanText: json['scan_text'] == null
        ? null
        : FilesScanReading.fromJson(json['scan_text'] as String),
    size: json['size'] == null ? null : json['size'] as int,
    space: json['space'] as String,
    version: json['version'] as int,
    wholeSpace: json['whole_space'] == null
        ? null
        : json['whole_space'] as bool,
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final bool available;
  final String? blake3;
  final FilesChildCount? childCount;
  final int contentVersion;
  final DateTime createdAt;
  final String id;
  final String kind;
  final String? mediaType;
  final DateTime modifiedAt;
  final String? modifiedBy;
  final String name;
  final String origin;
  final Paperwork? paperwork;
  final String? parent;
  final FilesScanReading? scanText;
  final int? size;
  final String space;
  final int version;
  final bool? wholeSpace;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'available': available,
    'blake3': blake3,
    if (childCount != null) 'child_count': childCount!.toJson(),
    'content_version': contentVersion,
    'created_at': createdAt.toUtc().toIso8601String(),
    'id': id,
    'kind': kind,
    'media_type': mediaType,
    'modified_at': modifiedAt.toUtc().toIso8601String(),
    'modified_by': modifiedBy,
    'name': name,
    'origin': origin,
    if (paperwork != null) 'paperwork': paperwork!.toJson(),
    'parent': parent,
    if (scanText != null) 'scan_text': scanText!.toJson(),
    'size': size,
    'space': space,
    'version': version,
    if (wholeSpace != null) 'whole_space': wholeSpace!,
  };
}

/// The body of `POST /nodes/stat`.
class FilesNodeIds {
  const FilesNodeIds({required this.ids});

  factory FilesNodeIds.fromJson(Map<String, dynamic> json) => FilesNodeIds(
    ids: (json['ids'] as List<dynamic>).map((item) => item as String).toList(),
  );

  final List<String> ids;
  Map<String, dynamic> toJson() => {'ids': ids.map((item) => item).toList()};
}

/// The answer of `POST /nodes/exists`: every id as it was sent, in one of two lists.
class FilesNodesExist {
  const FilesNodesExist({required this.exists, required this.gone});

  factory FilesNodesExist.fromJson(Map<String, dynamic> json) =>
      FilesNodesExist(
        exists: (json['exists'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        gone: (json['gone'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
      );

  final List<String> exists;
  final List<String> gone;
  Map<String, dynamic> toJson() => {
    'exists': exists.map((item) => item).toList(),
    'gone': gone.map((item) => item).toList(),
  };
}

/// The answer of `POST /nodes/stat`: the visible items and every other id unchanged.
class FilesNodesFound {
  const FilesNodesFound({required this.items, required this.notFound});

  factory FilesNodesFound.fromJson(Map<String, dynamic> json) =>
      FilesNodesFound(
        items: (json['items'] as List<dynamic>)
            .map((item) => FilesNode.fromJson(item as Map<String, dynamic>))
            .toList(),
        notFound: (json['not_found'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
      );

  final List<FilesNode> items;
  final List<String> notFound;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'not_found': notFound.map((item) => item).toList(),
  };
}

/// What to do when a live sibling has the requested name.
enum FilesOnConflict {
  fail('fail'),
  rename('rename'),
  replace('replace');

  const FilesOnConflict(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static FilesOnConflict fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown FilesOnConflict: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

class FilesPatchNode {
  const FilesPatchNode({this.name, this.onConflict, this.parent});

  factory FilesPatchNode.fromJson(Map<String, dynamic> json) => FilesPatchNode(
    name: json['name'] == null ? null : json['name'] as String,
    onConflict: json['on_conflict'] == null
        ? null
        : json['on_conflict'] as String,
    parent: json['parent'] == null ? null : json['parent'] as String,
  );

  final String? name;
  final String? onConflict;
  final String? parent;
  Map<String, dynamic> toJson() => {
    if (name != null) 'name': name!,
    if (onConflict != null) 'on_conflict': onConflict!,
    if (parent != null) 'parent': parent!,
  };
}

/// The answer of `GET /nodes/{id}/path`.
class FilesPath {
  const FilesPath({required this.items});

  factory FilesPath.fromJson(Map<String, dynamic> json) => FilesPath(
    items: (json['items'] as List<dynamic>)
        .map((item) => FilesPathItem.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<FilesPathItem> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// One node of a path.
class FilesPathItem {
  const FilesPathItem({
    required this.id,
    required this.kind,
    required this.name,
    this.wholeSpace,
  });

  factory FilesPathItem.fromJson(Map<String, dynamic> json) => FilesPathItem(
    id: json['id'] as String,
    kind: json['kind'] as String,
    name: json['name'] as String,
    wholeSpace: json['whole_space'] == null
        ? null
        : json['whole_space'] as bool,
  );

  final String id;
  final String kind;
  final String name;
  final bool? wholeSpace;
  Map<String, dynamic> toJson() => {
    'id': id,
    'kind': kind,
    'name': name,
    if (wholeSpace != null) 'whole_space': wholeSpace!,
  };
}

class FilesPlacedChild {
  const FilesPlacedChild({
    required this.available,
    required this.blake3,
    this.childCount,
    required this.contentVersion,
    required this.createdAt,
    required this.id,
    required this.kind,
    required this.mediaType,
    required this.modifiedAt,
    required this.modifiedBy,
    required this.name,
    required this.origin,
    this.paperwork,
    required this.parent,
    this.scanText,
    required this.size,
    required this.space,
    required this.version,
    this.wholeSpace,
    this.previous,
  });

  factory FilesPlacedChild.fromJson(
    Map<String, dynamic> json,
  ) => FilesPlacedChild(
    available: json['available'] as bool,
    blake3: json['blake3'] == null ? null : json['blake3'] as String,
    childCount: json['child_count'] == null
        ? null
        : FilesChildCount.fromJson(json['child_count'] as Map<String, dynamic>),
    contentVersion: json['content_version'] as int,
    createdAt: DateTime.parse(json['created_at'] as String),
    id: json['id'] as String,
    kind: json['kind'] as String,
    mediaType: json['media_type'] == null ? null : json['media_type'] as String,
    modifiedAt: DateTime.parse(json['modified_at'] as String),
    modifiedBy: json['modified_by'] == null
        ? null
        : json['modified_by'] as String,
    name: json['name'] as String,
    origin: json['origin'] as String,
    paperwork: json['paperwork'] == null
        ? null
        : Paperwork.fromJson(json['paperwork'] as Map<String, dynamic>),
    parent: json['parent'] == null ? null : json['parent'] as String,
    scanText: json['scan_text'] == null
        ? null
        : FilesScanReading.fromJson(json['scan_text'] as String),
    size: json['size'] == null ? null : json['size'] as int,
    space: json['space'] as String,
    version: json['version'] as int,
    wholeSpace: json['whole_space'] == null
        ? null
        : json['whole_space'] as bool,
    previous: json['previous'] == null ? null : json['previous'] as String,
  );

  final bool available;
  final String? blake3;
  final FilesChildCount? childCount;
  final int contentVersion;
  final DateTime createdAt;
  final String id;
  final String kind;
  final String? mediaType;
  final DateTime modifiedAt;
  final String? modifiedBy;
  final String name;
  final String origin;
  final Paperwork? paperwork;
  final String? parent;
  final FilesScanReading? scanText;
  final int? size;
  final String space;
  final int version;
  final bool? wholeSpace;
  final String? previous;
  Map<String, dynamic> toJson() => {
    'available': available,
    'blake3': blake3,
    if (childCount != null) 'child_count': childCount!.toJson(),
    'content_version': contentVersion,
    'created_at': createdAt.toUtc().toIso8601String(),
    'id': id,
    'kind': kind,
    'media_type': mediaType,
    'modified_at': modifiedAt.toUtc().toIso8601String(),
    'modified_by': modifiedBy,
    'name': name,
    'origin': origin,
    if (paperwork != null) 'paperwork': paperwork!.toJson(),
    'parent': parent,
    if (scanText != null) 'scan_text': scanText!.toJson(),
    'size': size,
    'space': space,
    'version': version,
    if (wholeSpace != null) 'whole_space': wholeSpace!,
    if (previous != null) 'previous': previous!,
  };
}

class FilesPlacedChildren {
  const FilesPlacedChildren({required this.items});

  factory FilesPlacedChildren.fromJson(Map<String, dynamic> json) =>
      FilesPlacedChildren(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => FilesPlacedChild.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<FilesPlacedChild> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// The body of `PATCH /spaces/{id}`.
class FilesRenameSpace {
  const FilesRenameSpace({required this.name});

  factory FilesRenameSpace.fromJson(Map<String, dynamic> json) =>
      FilesRenameSpace(name: json['name'] as String);

  final String name;
  Map<String, dynamic> toJson() => {'name': name};
}

/// The restore conflict policy.
enum FilesRestoreConflict {
  fail('fail'),
  rename('rename');

  const FilesRestoreConflict(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static FilesRestoreConflict fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown FilesRestoreConflict: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// The body of `POST /trash/{id}/restore`.
class FilesRestoreNode {
  const FilesRestoreNode({this.onConflict, this.parent});

  factory FilesRestoreNode.fromJson(Map<String, dynamic> json) =>
      FilesRestoreNode(
        onConflict: json['on_conflict'] == null
            ? null
            : FilesRestoreConflict.fromJson(json['on_conflict'] as String),
        parent: json['parent'] == null ? null : json['parent'] as String,
      );

  final FilesRestoreConflict? onConflict;
  final String? parent;
  Map<String, dynamic> toJson() => {
    if (onConflict != null) 'on_conflict': onConflict!.toJson(),
    if (parent != null) 'parent': parent!,
  };
}

/// What a person is told about the reading of a scan.
enum FilesScanReading {
  waiting('waiting'),
  read('read'),
  partial('partial'),
  noWords('no-words'),
  failed('failed'),
  off('off');

  const FilesScanReading(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static FilesScanReading fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown FilesScanReading: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// One visible file or folder that matched.
class FilesSearchItem {
  const FilesSearchItem({
    required this.deepLink,
    required this.icon,
    required this.id,
    this.mime,
    required this.score,
    required this.snippet,
    this.subtitle,
    required this.title,
    required this.type_,
    required this.updatedAt,
    this.webUrl,
  });

  factory FilesSearchItem.fromJson(Map<String, dynamic> json) =>
      FilesSearchItem(
        deepLink: json['deep_link'] as String,
        icon: json['icon'] as String,
        id: json['id'] as String,
        mime: json['mime'] == null ? null : json['mime'] as String,
        score: json['score'] as double,
        snippet: json['snippet'] as String,
        subtitle: json['subtitle'] == null ? null : json['subtitle'] as String,
        title: json['title'] as String,
        type_: json['type'] as String,
        updatedAt: json['updated_at'] as String,
        webUrl: json['web_url'] == null ? null : json['web_url'] as String,
      );

  final String deepLink;
  final String icon;
  final String id;
  final String? mime;
  final double score;
  final String snippet;
  final String? subtitle;
  final String title;
  final String type_;
  final String updatedAt;
  final String? webUrl;
  Map<String, dynamic> toJson() => {
    'deep_link': deepLink,
    'icon': icon,
    'id': id,
    if (mime != null) 'mime': mime!,
    'score': score,
    'snippet': snippet,
    if (subtitle != null) 'subtitle': subtitle!,
    'title': title,
    'type': type_,
    'updated_at': updatedAt,
    if (webUrl != null) 'web_url': webUrl!,
  };
}

/// One page of Files search results.
class FilesSearchResponse {
  const FilesSearchResponse({
    required this.items,
    this.nextCursor,
    required this.truncated,
  });

  factory FilesSearchResponse.fromJson(Map<String, dynamic> json) =>
      FilesSearchResponse(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => FilesSearchItem.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
        truncated: json['truncated'] as bool,
      );

  final List<FilesSearchItem> items;
  final String? nextCursor;
  final bool truncated;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
    'truncated': truncated,
  };
}

/// One space of the listing.
class FilesSpace {
  const FilesSpace({
    this.audience,
    this.canEdit,
    required this.id,
    required this.kind,
    required this.name,
    required this.root,
    required this.state,
  });

  factory FilesSpace.fromJson(Map<String, dynamic> json) => FilesSpace(
    audience: json['audience'] == null
        ? null
        : FilesSpaceAudience.fromJson(json['audience'] as String),
    canEdit: json['can_edit'] == null ? null : json['can_edit'] as bool,
    id: json['id'] as String,
    kind: FilesSpaceKind.fromJson(json['kind'] as String),
    name: json['name'] == null ? null : json['name'] as String,
    root: json['root'] as String,
    state: json['state'] as String,
  );

  final FilesSpaceAudience? audience;
  final bool? canEdit;
  final String id;
  final FilesSpaceKind kind;
  final String? name;
  final String root;
  final String state;
  Map<String, dynamic> toJson() => {
    if (audience != null) 'audience': audience!.toJson(),
    if (canEdit != null) 'can_edit': canEdit!,
    'id': id,
    'kind': kind.toJson(),
    'name': name,
    'root': root,
    'state': state,
  };
}

/// Who a shared space gives access to.
enum FilesSpaceAudience {
  members('members'),
  everyone('everyone');

  const FilesSpaceAudience(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static FilesSpaceAudience fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown FilesSpaceAudience: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// What a space is.
enum FilesSpaceKind {
  home('home'),
  shared('shared'),
  orphaned('orphaned');

  const FilesSpaceKind(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static FilesSpaceKind fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown FilesSpaceKind: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// What a new shared space grants.
enum FilesSpaceRole {
  editor('editor'),
  viewer('viewer');

  const FilesSpaceRole(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static FilesSpaceRole fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown FilesSpaceRole: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// The listing's body.
class FilesSpaces {
  const FilesSpaces({required this.items});

  factory FilesSpaces.fromJson(Map<String, dynamic> json) => FilesSpaces(
    items: (json['items'] as List<dynamic>)
        .map((item) => FilesSpace.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<FilesSpace> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// One trashed node as `GET /spaces/{id}/trash` returns it.
class FilesTrashItem {
  const FilesTrashItem({
    required this.available,
    required this.blake3,
    this.childCount,
    required this.contentVersion,
    required this.createdAt,
    required this.id,
    required this.kind,
    required this.mediaType,
    required this.modifiedAt,
    required this.modifiedBy,
    required this.name,
    required this.origin,
    this.paperwork,
    required this.parent,
    this.scanText,
    required this.size,
    required this.space,
    required this.version,
    this.wholeSpace,
    this.originalAncestorIds,
    required this.originalPath,
    required this.purgeAt,
    required this.trashedAt,
    required this.trashedBy,
  });

  factory FilesTrashItem.fromJson(Map<String, dynamic> json) => FilesTrashItem(
    available: json['available'] as bool,
    blake3: json['blake3'] == null ? null : json['blake3'] as String,
    childCount: json['child_count'] == null
        ? null
        : FilesChildCount.fromJson(json['child_count'] as Map<String, dynamic>),
    contentVersion: json['content_version'] as int,
    createdAt: DateTime.parse(json['created_at'] as String),
    id: json['id'] as String,
    kind: json['kind'] as String,
    mediaType: json['media_type'] == null ? null : json['media_type'] as String,
    modifiedAt: DateTime.parse(json['modified_at'] as String),
    modifiedBy: json['modified_by'] == null
        ? null
        : json['modified_by'] as String,
    name: json['name'] as String,
    origin: json['origin'] as String,
    paperwork: json['paperwork'] == null
        ? null
        : Paperwork.fromJson(json['paperwork'] as Map<String, dynamic>),
    parent: json['parent'] == null ? null : json['parent'] as String,
    scanText: json['scan_text'] == null
        ? null
        : FilesScanReading.fromJson(json['scan_text'] as String),
    size: json['size'] == null ? null : json['size'] as int,
    space: json['space'] as String,
    version: json['version'] as int,
    wholeSpace: json['whole_space'] == null
        ? null
        : json['whole_space'] as bool,
    originalAncestorIds: json['original_ancestor_ids'] == null
        ? null
        : (json['original_ancestor_ids'] as List<dynamic>)
              .map((item) => item as String)
              .toList(),
    originalPath: json['original_path'] as String,
    purgeAt: DateTime.parse(json['purge_at'] as String),
    trashedAt: DateTime.parse(json['trashed_at'] as String),
    trashedBy: json['trashed_by'] == null ? null : json['trashed_by'] as String,
  );

  final bool available;
  final String? blake3;
  final FilesChildCount? childCount;
  final int contentVersion;
  final DateTime createdAt;
  final String id;
  final String kind;
  final String? mediaType;
  final DateTime modifiedAt;
  final String? modifiedBy;
  final String name;
  final String origin;
  final Paperwork? paperwork;
  final String? parent;
  final FilesScanReading? scanText;
  final int? size;
  final String space;
  final int version;
  final bool? wholeSpace;
  final List<String>? originalAncestorIds;
  final String originalPath;
  final DateTime purgeAt;
  final DateTime trashedAt;
  final String? trashedBy;
  Map<String, dynamic> toJson() => {
    'available': available,
    'blake3': blake3,
    if (childCount != null) 'child_count': childCount!.toJson(),
    'content_version': contentVersion,
    'created_at': createdAt.toUtc().toIso8601String(),
    'id': id,
    'kind': kind,
    'media_type': mediaType,
    'modified_at': modifiedAt.toUtc().toIso8601String(),
    'modified_by': modifiedBy,
    'name': name,
    'origin': origin,
    if (paperwork != null) 'paperwork': paperwork!.toJson(),
    'parent': parent,
    if (scanText != null) 'scan_text': scanText!.toJson(),
    'size': size,
    'space': space,
    'version': version,
    if (wholeSpace != null) 'whole_space': wholeSpace!,
    if (originalAncestorIds != null)
      'original_ancestor_ids': originalAncestorIds!
          .map((item) => item)
          .toList(),
    'original_path': originalPath,
    'purge_at': purgeAt.toUtc().toIso8601String(),
    'trashed_at': trashedAt.toUtc().toIso8601String(),
    'trashed_by': trashedBy,
  };
}

/// One page of the trash: a `Page<TrashItem>` for the API document.
class FilesTrashPage {
  const FilesTrashPage({required this.items, required this.nextCursor});

  factory FilesTrashPage.fromJson(Map<String, dynamic> json) => FilesTrashPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => FilesTrashItem.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<FilesTrashItem> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

class FolderObservation {
  const FolderObservation({required this.state});

  factory FolderObservation.fromJson(Map<String, dynamic> json) =>
      FolderObservation(state: json['state'] as String);

  final String state;
  Map<String, dynamic> toJson() => {'state': state};
}

class FolderSyncReport {
  const FolderSyncReport({
    this.receivedAt,
    required this.stale,
    required this.state,
  });

  factory FolderSyncReport.fromJson(Map<String, dynamic> json) =>
      FolderSyncReport(
        receivedAt: json['received_at'] == null
            ? null
            : json['received_at'] as String,
        stale: json['stale'] as bool,
        state: json['state'] as String,
      );

  final String? receivedAt;
  final bool stale;
  final String state;
  Map<String, dynamic> toJson() => {
    if (receivedAt != null) 'received_at': receivedAt!,
    'stale': stale,
    'state': state,
  };
}

class FormerHouseholdMember {
  const FormerHouseholdMember({required this.displayName, required this.id});

  factory FormerHouseholdMember.fromJson(Map<String, dynamic> json) =>
      FormerHouseholdMember(
        displayName: json['display_name'] as String,
        id: json['id'] as String,
      );

  final String displayName;
  final String id;
  Map<String, dynamic> toJson() => {'display_name': displayName, 'id': id};
}

class FormerHouseholdMembers {
  const FormerHouseholdMembers({required this.items, required this.nextCursor});

  factory FormerHouseholdMembers.fromJson(Map<String, dynamic> json) =>
      FormerHouseholdMembers(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) =>
                  FormerHouseholdMember.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<FormerHouseholdMember> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

/// A page of genres from this caller's visible tracks.
class GenrePage {
  const GenrePage({required this.items, this.nextCursor});

  factory GenrePage.fromJson(Map<String, dynamic> json) => GenrePage(
    items: (json['items'] as List<dynamic>)
        .map((item) => GenreSummary.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<GenreSummary> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// One genre from this caller's visible tracks.
class GenreSummary {
  const GenreSummary({
    required this.albumCount,
    required this.name,
    required this.trackCount,
  });

  factory GenreSummary.fromJson(Map<String, dynamic> json) => GenreSummary(
    albumCount: json['album_count'] as int,
    name: json['name'] as String,
    trackCount: json['track_count'] as int,
  );

  final int albumCount;
  final String name;
  final int trackCount;
  Map<String, dynamic> toJson() => {
    'album_count': albumCount,
    'name': name,
    'track_count': trackCount,
  };
}

/// A folder of the server's disks that can be added or looked into.
class HostFolder {
  const HostFolder({required this.name, required this.path});

  factory HostFolder.fromJson(Map<String, dynamic> json) =>
      HostFolder(name: json['name'] as String, path: json['path'] as String);

  final String name;
  final String path;
  Map<String, dynamic> toJson() => {'name': name, 'path': path};
}

/// The body of `GET /api/v1/admin/files/mount-roots/{root}/folders`.
class HostFolders {
  const HostFolders({required this.items, required this.more});

  factory HostFolders.fromJson(Map<String, dynamic> json) => HostFolders(
    items: (json['items'] as List<dynamic>)
        .map((item) => HostFolder.fromJson(item as Map<String, dynamic>))
        .toList(),
    more: json['more'] as bool,
  );

  final List<HostFolder> items;
  final bool more;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'more': more,
  };
}

class Household {
  const Household({
    required this.createdAt,
    required this.id,
    required this.name,
    this.etag,
  });

  factory Household.fromJson(Map<String, dynamic> json) => Household(
    createdAt: json['created_at'] as String,
    id: json['id'] as String,
    name: json['name'] as String,
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final String createdAt;
  final String id;
  final String name;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'created_at': createdAt,
    'id': id,
    'name': name,
  };
}

class HouseholdApp {
  const HouseholdApp({
    required this.icon,
    required this.id,
    required this.name,
    required this.tableId,
  });

  factory HouseholdApp.fromJson(Map<String, dynamic> json) => HouseholdApp(
    icon: json['icon'] as String,
    id: json['id'] as String,
    name: json['name'] as String,
    tableId: json['table_id'] as String,
  );

  final String icon;
  final String id;
  final String name;
  final String tableId;
  Map<String, dynamic> toJson() => {
    'icon': icon,
    'id': id,
    'name': name,
    'table_id': tableId,
  };
}

class HouseholdAppEntry {
  const HouseholdAppEntry({
    required this.icon,
    required this.id,
    required this.name,
  });

  factory HouseholdAppEntry.fromJson(Map<String, dynamic> json) =>
      HouseholdAppEntry(
        icon: json['icon'] as String,
        id: json['id'] as String,
        name: json['name'] as String,
      );

  final String icon;
  final String id;
  final String name;
  Map<String, dynamic> toJson() => {'icon': icon, 'id': id, 'name': name};
}

class HouseholdAppListing {
  const HouseholdAppListing({required this.items});

  factory HouseholdAppListing.fromJson(Map<String, dynamic> json) =>
      HouseholdAppListing(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) =>
                  HouseholdAppEntry.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<HouseholdAppEntry> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// The body of `PUT /admin/files/mounts/{id}/households`.
class HouseholdList {
  const HouseholdList({required this.households});

  factory HouseholdList.fromJson(Map<String, dynamic> json) => HouseholdList(
    households: (json['households'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
  );

  final List<String> households;
  Map<String, dynamic> toJson() => {
    'households': households.map((item) => item).toList(),
  };
}

class HouseholdMember {
  const HouseholdMember({
    required this.displayName,
    required this.email,
    required this.id,
    this.kind,
    required this.role,
    required this.username,
  });

  factory HouseholdMember.fromJson(Map<String, dynamic> json) =>
      HouseholdMember(
        displayName: json['display_name'] as String,
        email: json['email'] == null ? null : json['email'] as String,
        id: json['id'] as String,
        kind: json['kind'] == null ? null : json['kind'] as String,
        role: json['role'] as String,
        username: json['username'] as String,
      );

  final String displayName;
  final String? email;
  final String id;
  final String? kind;
  final String role;
  final String username;
  Map<String, dynamic> toJson() => {
    'display_name': displayName,
    'email': email,
    'id': id,
    if (kind != null) 'kind': kind!,
    'role': role,
    'username': username,
  };
}

class HouseholdMembers {
  const HouseholdMembers({required this.items, required this.nextCursor});

  factory HouseholdMembers.fromJson(Map<String, dynamic> json) =>
      HouseholdMembers(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => HouseholdMember.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<HouseholdMember> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

class HouseholdName {
  const HouseholdName({required this.name});

  factory HouseholdName.fromJson(Map<String, dynamic> json) =>
      HouseholdName(name: json['name'] as String);

  final String name;
  Map<String, dynamic> toJson() => {'name': name};
}

/// The body of the household-quota responses.
class HouseholdQuota {
  const HouseholdQuota({required this.householdId, required this.limitBytes});

  factory HouseholdQuota.fromJson(Map<String, dynamic> json) => HouseholdQuota(
    householdId: json['household_id'] as String,
    limitBytes: json['limit_bytes'] as int,
  );

  final String householdId;
  final int limitBytes;
  Map<String, dynamic> toJson() => {
    'household_id': householdId,
    'limit_bytes': limitBytes,
  };
}

class HouseholdRoleChange {
  const HouseholdRoleChange({required this.role});

  factory HouseholdRoleChange.fromJson(Map<String, dynamic> json) =>
      HouseholdRoleChange(role: json['role'] as String);

  final String role;
  Map<String, dynamic> toJson() => {'role': role};
}

class HouseholdTable {
  const HouseholdTable({
    required this.fields,
    required this.id,
    required this.revision,
    required this.role,
    required this.title,
    this.etag,
  });

  factory HouseholdTable.fromJson(Map<String, dynamic> json) => HouseholdTable(
    fields: (json['fields'] as List<dynamic>)
        .map((item) => TableField.fromJson(item as Map<String, dynamic>))
        .toList(),
    id: json['id'] as String,
    revision: json['revision'] as int,
    role: TableRole.fromJson(json['role'] as String),
    title: json['title'] as String,
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final List<TableField> fields;
  final String id;
  final int revision;
  final TableRole role;
  final String title;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'fields': fields.map((item) => item.toJson()).toList(),
    'id': id,
    'revision': revision,
    'role': role.toJson(),
    'title': title,
  };
}

class HouseholdTablePage {
  const HouseholdTablePage({required this.items});

  factory HouseholdTablePage.fromJson(Map<String, dynamic> json) =>
      HouseholdTablePage(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => HouseholdTable.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<HouseholdTable> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

class IdentityProvider {
  const IdentityProvider({
    required this.allowAccountCreation,
    required this.clientId,
    required this.displayName,
    required this.enabled,
    required this.hasClientSecret,
    required this.id,
    required this.issuer,
    required this.scopes,
    required this.slug,
    required this.trustedForAutoJoin,
  });

  factory IdentityProvider.fromJson(Map<String, dynamic> json) =>
      IdentityProvider(
        allowAccountCreation: json['allow_account_creation'] as bool,
        clientId: json['client_id'] as String,
        displayName: json['display_name'] as String,
        enabled: json['enabled'] as bool,
        hasClientSecret: json['has_client_secret'] as bool,
        id: json['id'] as String,
        issuer: json['issuer'] as String,
        scopes: (json['scopes'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        slug: json['slug'] as String,
        trustedForAutoJoin: json['trusted_for_auto_join'] as bool,
      );

  final bool allowAccountCreation;
  final String clientId;
  final String displayName;
  final bool enabled;
  final bool hasClientSecret;
  final String id;
  final String issuer;
  final List<String> scopes;
  final String slug;
  final bool trustedForAutoJoin;
  Map<String, dynamic> toJson() => {
    'allow_account_creation': allowAccountCreation,
    'client_id': clientId,
    'display_name': displayName,
    'enabled': enabled,
    'has_client_secret': hasClientSecret,
    'id': id,
    'issuer': issuer,
    'scopes': scopes.map((item) => item).toList(),
    'slug': slug,
    'trusted_for_auto_join': trustedForAutoJoin,
  };
}

class IdentityProviderChange {
  const IdentityProviderChange({
    required this.allowAccountCreation,
    required this.clientId,
    this.clientSecret,
    required this.displayName,
    required this.enabled,
    required this.scopes,
    required this.trustedForAutoJoin,
  });

  factory IdentityProviderChange.fromJson(Map<String, dynamic> json) =>
      IdentityProviderChange(
        allowAccountCreation: json['allow_account_creation'] as bool,
        clientId: json['client_id'] as String,
        clientSecret: json['client_secret'] == null
            ? null
            : json['client_secret'] as String,
        displayName: json['display_name'] as String,
        enabled: json['enabled'] as bool,
        scopes: (json['scopes'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        trustedForAutoJoin: json['trusted_for_auto_join'] as bool,
      );

  final bool allowAccountCreation;
  final String clientId;
  final String? clientSecret;
  final String displayName;
  final bool enabled;
  final List<String> scopes;
  final bool trustedForAutoJoin;
  Map<String, dynamic> toJson() => {
    'allow_account_creation': allowAccountCreation,
    'client_id': clientId,
    if (clientSecret != null) 'client_secret': clientSecret!,
    'display_name': displayName,
    'enabled': enabled,
    'scopes': scopes.map((item) => item).toList(),
    'trusted_for_auto_join': trustedForAutoJoin,
  };
}

class IdentityProviderRequest {
  const IdentityProviderRequest({
    this.allowAccountCreation,
    required this.clientId,
    this.clientSecret,
    required this.displayName,
    this.enabled,
    required this.issuer,
    this.scopes,
    required this.slug,
    this.trustedForAutoJoin,
  });

  factory IdentityProviderRequest.fromJson(Map<String, dynamic> json) =>
      IdentityProviderRequest(
        allowAccountCreation: json['allow_account_creation'] == null
            ? null
            : json['allow_account_creation'] as bool,
        clientId: json['client_id'] as String,
        clientSecret: json['client_secret'] == null
            ? null
            : json['client_secret'] as String,
        displayName: json['display_name'] as String,
        enabled: json['enabled'] == null ? null : json['enabled'] as bool,
        issuer: json['issuer'] as String,
        scopes: json['scopes'] == null
            ? null
            : (json['scopes'] as List<dynamic>)
                  .map((item) => item as String)
                  .toList(),
        slug: json['slug'] as String,
        trustedForAutoJoin: json['trusted_for_auto_join'] == null
            ? null
            : json['trusted_for_auto_join'] as bool,
      );

  final bool? allowAccountCreation;
  final String clientId;
  final String? clientSecret;
  final String displayName;
  final bool? enabled;
  final String issuer;
  final List<String>? scopes;
  final String slug;
  final bool? trustedForAutoJoin;
  Map<String, dynamic> toJson() => {
    if (allowAccountCreation != null)
      'allow_account_creation': allowAccountCreation!,
    'client_id': clientId,
    if (clientSecret != null) 'client_secret': clientSecret!,
    'display_name': displayName,
    if (enabled != null) 'enabled': enabled!,
    'issuer': issuer,
    if (scopes != null) 'scopes': scopes!.map((item) => item).toList(),
    'slug': slug,
    if (trustedForAutoJoin != null)
      'trusted_for_auto_join': trustedForAutoJoin!,
  };
}

class IdentityProviders {
  const IdentityProviders({required this.items});

  factory IdentityProviders.fromJson(Map<String, dynamic> json) =>
      IdentityProviders(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => IdentityProvider.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<IdentityProvider> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// One change a server admin made.
class InstanceAuditItem {
  const InstanceAuditItem({
    required this.accountId,
    required this.action,
    required this.details,
    required this.id,
    required this.module,
    required this.objectId,
    required this.occurredAt,
  });

  factory InstanceAuditItem.fromJson(Map<String, dynamic> json) =>
      InstanceAuditItem(
        accountId: json['account_id'] as String,
        action: json['action'] as String,
        details: (json['details'] as Map<String, dynamic>).map(
          (key, item) => MapEntry(key, item as Object?),
        ),
        id: json['id'] as String,
        module: json['module'] as String,
        objectId: json['object_id'] as String,
        occurredAt: json['occurred_at'] as String,
      );

  final String accountId;
  final String action;
  final Map<String, Object?> details;
  final String id;
  final String module;
  final String objectId;
  final String occurredAt;
  Map<String, dynamic> toJson() => {
    'account_id': accountId,
    'action': action,
    'details': details.map((key, item) => MapEntry(key, item)),
    'id': id,
    'module': module,
    'object_id': objectId,
    'occurred_at': occurredAt,
  };
}

/// One page of the server's audit log, newest first.
class InstanceAuditPage {
  const InstanceAuditPage({required this.items, this.nextCursor});

  factory InstanceAuditPage.fromJson(Map<String, dynamic> json) =>
      InstanceAuditPage(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) =>
                  InstanceAuditItem.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<InstanceAuditItem> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

class Invitation {
  const Invitation({
    required this.createdAt,
    required this.expiresAt,
    required this.id,
    required this.maxUses,
    required this.role,
    required this.uses,
  });

  factory Invitation.fromJson(Map<String, dynamic> json) => Invitation(
    createdAt: json['created_at'] as String,
    expiresAt: json['expires_at'] as String,
    id: json['id'] as String,
    maxUses: json['max_uses'] as int,
    role: json['role'] as String,
    uses: json['uses'] as int,
  );

  final String createdAt;
  final String expiresAt;
  final String id;
  final int maxUses;
  final String role;
  final int uses;
  Map<String, dynamic> toJson() => {
    'created_at': createdAt,
    'expires_at': expiresAt,
    'id': id,
    'max_uses': maxUses,
    'role': role,
    'uses': uses,
  };
}

class InvitationAcceptance {
  const InvitationAcceptance({required this.token});

  factory InvitationAcceptance.fromJson(Map<String, dynamic> json) =>
      InvitationAcceptance(token: json['token'] as String);

  final String token;
  Map<String, dynamic> toJson() => {'token': token};
}

class InvitationRequest {
  const InvitationRequest({
    this.expiresInDays,
    this.maxUses,
    required this.role,
  });

  factory InvitationRequest.fromJson(Map<String, dynamic> json) =>
      InvitationRequest(
        expiresInDays: json['expires_in_days'] == null
            ? null
            : json['expires_in_days'] as int,
        maxUses: json['max_uses'] == null ? null : json['max_uses'] as int,
        role: json['role'] as String,
      );

  final int? expiresInDays;
  final int? maxUses;
  final String role;
  Map<String, dynamic> toJson() => {
    if (expiresInDays != null) 'expires_in_days': expiresInDays!,
    if (maxUses != null) 'max_uses': maxUses!,
    'role': role,
  };
}

class Invitations {
  const Invitations({required this.items, required this.nextCursor});

  factory Invitations.fromJson(Map<String, dynamic> json) => Invitations(
    items: (json['items'] as List<dynamic>)
        .map((item) => Invitation.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<Invitation> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

/// A safe job summary. The payload is intentionally absent.
class JobItem {
  const JobItem({
    required this.attempt,
    required this.createdAt,
    this.errorCode,
    this.finishedAt,
    required this.id,
    required this.kind,
    required this.maxAttempts,
    required this.priority,
    required this.queue,
    required this.runAt,
    required this.state,
    required this.updatedAt,
  });

  factory JobItem.fromJson(Map<String, dynamic> json) => JobItem(
    attempt: json['attempt'] as int,
    createdAt: json['created_at'] as String,
    errorCode: json['error_code'] == null ? null : json['error_code'] as String,
    finishedAt: json['finished_at'] == null
        ? null
        : json['finished_at'] as String,
    id: json['id'] as String,
    kind: json['kind'] as String,
    maxAttempts: json['max_attempts'] as int,
    priority: json['priority'] as int,
    queue: json['queue'] as String,
    runAt: json['run_at'] as String,
    state: json['state'] as String,
    updatedAt: json['updated_at'] as String,
  );

  final int attempt;
  final String createdAt;
  final String? errorCode;
  final String? finishedAt;
  final String id;
  final String kind;
  final int maxAttempts;
  final int priority;
  final String queue;
  final String runAt;
  final String state;
  final String updatedAt;
  Map<String, dynamic> toJson() => {
    'attempt': attempt,
    'created_at': createdAt,
    if (errorCode != null) 'error_code': errorCode!,
    if (finishedAt != null) 'finished_at': finishedAt!,
    'id': id,
    'kind': kind,
    'max_attempts': maxAttempts,
    'priority': priority,
    'queue': queue,
    'run_at': runAt,
    'state': state,
    'updated_at': updatedAt,
  };
}

/// One page of household jobs.
class JobPage {
  const JobPage({required this.items, this.nextCursor});

  factory JobPage.fromJson(Map<String, dynamic> json) => JobPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => JobItem.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<JobItem> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

class JoinRule {
  const JoinRule({
    this.claim,
    required this.id,
    required this.matchKind,
    required this.providerId,
    required this.role,
    required this.status,
    required this.value,
  });

  factory JoinRule.fromJson(Map<String, dynamic> json) => JoinRule(
    claim: json['claim'] == null ? null : json['claim'] as String,
    id: json['id'] as String,
    matchKind: json['match_kind'] as String,
    providerId: json['provider_id'] as String,
    role: json['role'] as String,
    status: json['status'] as String,
    value: json['value'] as String,
  );

  final String? claim;
  final String id;
  final String matchKind;
  final String providerId;
  final String role;
  final String status;
  final String value;
  Map<String, dynamic> toJson() => {
    if (claim != null) 'claim': claim!,
    'id': id,
    'match_kind': matchKind,
    'provider_id': providerId,
    'role': role,
    'status': status,
    'value': value,
  };
}

class JoinRuleProvider {
  const JoinRuleProvider({required this.displayName, required this.id});

  factory JoinRuleProvider.fromJson(Map<String, dynamic> json) =>
      JoinRuleProvider(
        displayName: json['display_name'] as String,
        id: json['id'] as String,
      );

  final String displayName;
  final String id;
  Map<String, dynamic> toJson() => {'display_name': displayName, 'id': id};
}

class JoinRuleRequest {
  const JoinRuleRequest({
    this.claim,
    required this.matchKind,
    required this.providerId,
    required this.role,
    required this.value,
  });

  factory JoinRuleRequest.fromJson(Map<String, dynamic> json) =>
      JoinRuleRequest(
        claim: json['claim'] == null ? null : json['claim'] as String,
        matchKind: json['match_kind'] as String,
        providerId: json['provider_id'] as String,
        role: json['role'] as String,
        value: json['value'] as String,
      );

  final String? claim;
  final String matchKind;
  final String providerId;
  final String role;
  final String value;
  Map<String, dynamic> toJson() => {
    if (claim != null) 'claim': claim!,
    'match_kind': matchKind,
    'provider_id': providerId,
    'role': role,
    'value': value,
  };
}

class JoinRules {
  const JoinRules({required this.items, required this.providers});

  factory JoinRules.fromJson(Map<String, dynamic> json) => JoinRules(
    items: (json['items'] as List<dynamic>)
        .map((item) => JoinRule.fromJson(item as Map<String, dynamic>))
        .toList(),
    providers: (json['providers'] as List<dynamic>)
        .map((item) => JoinRuleProvider.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<JoinRule> items;
  final List<JoinRuleProvider> providers;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'providers': providers.map((item) => item.toJson()).toList(),
  };
}

/// What became of the last update that changed the schema.
class LastUpdate {
  const LastUpdate({required this.at, required this.outcome, this.reason});

  factory LastUpdate.fromJson(Map<String, dynamic> json) => LastUpdate(
    at: DateTime.parse(json['at'] as String),
    outcome: UpdateOutcome.fromJson(json['outcome'] as String),
    reason: json['reason'] == null ? null : json['reason'] as String,
  );

  final DateTime at;
  final UpdateOutcome outcome;
  final String? reason;
  Map<String, dynamic> toJson() => {
    'at': at.toUtc().toIso8601String(),
    'outcome': outcome.toJson(),
    if (reason != null) 'reason': reason!,
  };
}

/// The counts `GET /library` reports.
class LibraryStatus {
  const LibraryStatus({
    required this.albums,
    required this.artists,
    required this.failed,
    this.lastIndexedAt,
    this.mounted,
    required this.pending,
    required this.tracks,
  });

  factory LibraryStatus.fromJson(Map<String, dynamic> json) => LibraryStatus(
    albums: json['albums'] as int,
    artists: json['artists'] as int,
    failed: (json['failed'] as List<dynamic>)
        .map((item) => FailedIndex.fromJson(item as Map<String, dynamic>))
        .toList(),
    lastIndexedAt: json['last_indexed_at'] == null
        ? null
        : DateTime.parse(json['last_indexed_at'] as String),
    mounted: json['mounted'] == null
        ? null
        : MountedSongs.fromJson(json['mounted'] as Map<String, dynamic>),
    pending: json['pending'] as int,
    tracks: json['tracks'] as int,
  );

  final int albums;
  final int artists;
  final List<FailedIndex> failed;
  final DateTime? lastIndexedAt;
  final MountedSongs? mounted;
  final int pending;
  final int tracks;
  Map<String, dynamic> toJson() => {
    'albums': albums,
    'artists': artists,
    'failed': failed.map((item) => item.toJson()).toList(),
    if (lastIndexedAt != null)
      'last_indexed_at': lastIndexedAt!.toUtc().toIso8601String(),
    if (mounted != null) 'mounted': mounted!.toJson(),
    'pending': pending,
    'tracks': tracks,
  };
}

/// One live link.
class LinkItem {
  const LinkItem({
    required this.createdAt,
    this.createdBy,
    required this.expiresAt,
    required this.hasPassword,
    required this.id,
    required this.object,
    required this.role,
  });

  factory LinkItem.fromJson(Map<String, dynamic> json) => LinkItem(
    createdAt: json['created_at'] as String,
    createdBy: json['created_by'] == null ? null : json['created_by'] as String,
    expiresAt: json['expires_at'] as String,
    hasPassword: json['has_password'] as bool,
    id: json['id'] as String,
    object: ObjectDto.fromJson(json['object'] as Map<String, dynamic>),
    role: json['role'] as String,
  );

  final String createdAt;
  final String? createdBy;
  final String expiresAt;
  final bool hasPassword;
  final String id;
  final ObjectDto object;
  final String role;
  Map<String, dynamic> toJson() => {
    'created_at': createdAt,
    if (createdBy != null) 'created_by': createdBy!,
    'expires_at': expiresAt,
    'has_password': hasPassword,
    'id': id,
    'object': object.toJson(),
    'role': role,
  };
}

/// The body of `POST /share-links`.
class LinkRequest {
  const LinkRequest({
    this.expiresAt,
    required this.object,
    this.password,
    required this.role,
  });

  factory LinkRequest.fromJson(Map<String, dynamic> json) => LinkRequest(
    expiresAt: json['expires_at'] == null ? null : json['expires_at'] as String,
    object: json['object'] as String,
    password: json['password'] == null ? null : json['password'] as String,
    role: json['role'] as String,
  );

  final String? expiresAt;
  final String object;
  final String? password;
  final String role;
  Map<String, dynamic> toJson() => {
    if (expiresAt != null) 'expires_at': expiresAt!,
    'object': object,
    if (password != null) 'password': password!,
    'role': role,
  };
}

class LinkedIdentities {
  const LinkedIdentities({required this.items});

  factory LinkedIdentities.fromJson(Map<String, dynamic> json) =>
      LinkedIdentities(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => LinkedIdentity.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<LinkedIdentity> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

class LinkedIdentity {
  const LinkedIdentity({
    required this.email,
    required this.id,
    required this.iss,
    required this.linkedAt,
    required this.providerName,
    required this.sub,
  });

  factory LinkedIdentity.fromJson(Map<String, dynamic> json) => LinkedIdentity(
    email: json['email'] == null ? null : json['email'] as String,
    id: json['id'] as String,
    iss: json['iss'] as String,
    linkedAt: json['linked_at'] as String,
    providerName: json['provider_name'] as String,
    sub: json['sub'] as String,
  );

  final String? email;
  final String id;
  final String iss;
  final String linkedAt;
  final String providerName;
  final String sub;
  Map<String, dynamic> toJson() => {
    'email': email,
    'id': id,
    'iss': iss,
    'linked_at': linkedAt,
    'provider_name': providerName,
    'sub': sub,
  };
}

/// A note that links to the one asked for.
class LinkedNote {
  const LinkedNote({required this.id, required this.name});

  factory LinkedNote.fromJson(Map<String, dynamic> json) =>
      LinkedNote(id: json['id'] as String, name: json['name'] as String);

  final String id;
  final String name;
  Map<String, dynamic> toJson() => {'id': id, 'name': name};
}

/// One page of live links.
class LinksPage {
  const LinksPage({required this.items, this.nextCursor});

  factory LinksPage.fromJson(Map<String, dynamic> json) => LinksPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => LinkItem.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<LinkItem> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// Embedded lyrics for a caller-visible track.
class LyricsResponse {
  const LyricsResponse({this.lang, this.synced, this.unsynced});

  factory LyricsResponse.fromJson(Map<String, dynamic> json) => LyricsResponse(
    lang: json['lang'] == null ? null : json['lang'] as String,
    synced: json['synced'] == null
        ? null
        : (json['synced'] as List<dynamic>)
              .map((item) => SyncedLyric.fromJson(item as Map<String, dynamic>))
              .toList(),
    unsynced: json['unsynced'] == null ? null : json['unsynced'] as String,
  );

  final String? lang;
  final List<SyncedLyric>? synced;
  final String? unsynced;
  Map<String, dynamic> toJson() => {
    if (lang != null) 'lang': lang!,
    if (synced != null) 'synced': synced!.map((item) => item.toJson()).toList(),
    if (unsynced != null) 'unsynced': unsynced!,
  };
}

/// Which notifications to mark read: exactly one of the three.
class MarkRead {
  const MarkRead({this.all, this.before, this.ids});

  factory MarkRead.fromJson(Map<String, dynamic> json) => MarkRead(
    all: json['all'] == null ? null : json['all'] as bool,
    before: json['before'] == null ? null : json['before'] as String,
    ids: json['ids'] == null
        ? null
        : (json['ids'] as List<dynamic>).map((item) => item as String).toList(),
  );

  final bool? all;
  final String? before;
  final List<String>? ids;
  Map<String, dynamic> toJson() => {
    if (all != null) 'all': all!,
    if (before != null) 'before': before!,
    if (ids != null) 'ids': ids!.map((item) => item).toList(),
  };
}

/// What marking read did.
class MarkedRead {
  const MarkedRead({required this.unreadCount, required this.updated});

  factory MarkedRead.fromJson(Map<String, dynamic> json) => MarkedRead(
    unreadCount: json['unread_count'] as int,
    updated: json['updated'] as int,
  );

  final int unreadCount;
  final int updated;
  Map<String, dynamic> toJson() => {
    'unread_count': unreadCount,
    'updated': updated,
  };
}

class Me {
  const Me({
    required this.displayName,
    required this.email,
    required this.emailVerified,
    required this.id,
    required this.instanceAdmin,
    required this.language,
    this.passwordSignIn,
    required this.username,
    this.etag,
  });

  factory Me.fromJson(Map<String, dynamic> json) => Me(
    displayName: json['display_name'] as String,
    email: json['email'] == null ? null : json['email'] as String,
    emailVerified: json['email_verified'] as bool,
    id: json['id'] as String,
    instanceAdmin: json['instance_admin'] as bool,
    language: json['language'] == null ? null : json['language'] as String,
    passwordSignIn: json['password_sign_in'] == null
        ? null
        : json['password_sign_in'] as bool,
    username: json['username'] as String,
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final String displayName;
  final String? email;
  final bool emailVerified;
  final String id;
  final bool instanceAdmin;
  final String? language;
  final bool? passwordSignIn;
  final String username;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'display_name': displayName,
    'email': email,
    'email_verified': emailVerified,
    'id': id,
    'instance_admin': instanceAdmin,
    'language': language,
    if (passwordSignIn != null) 'password_sign_in': passwordSignIn!,
    'username': username,
  };
}

class MeChange {
  const MeChange({this.displayName, this.language, this.username});

  factory MeChange.fromJson(Map<String, dynamic> json) => MeChange(
    displayName: json['display_name'] == null
        ? null
        : json['display_name'] as String,
    language: json.containsKey('language')
        ? (json['language'] == null
              ? const Patch.clear()
              : Patch.set(json['language'] as String))
        : null,
    username: json['username'] == null ? null : json['username'] as String,
  );

  final String? displayName;
  final Patch<String>? language;
  final String? username;
  Map<String, dynamic> toJson() => {
    if (displayName != null) 'display_name': displayName!,
    if (language != null)
      'language': switch (language!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (username != null) 'username': username!,
  };
}

class MemberSignOutRequest {
  const MemberSignOutRequest({this.revokeAppCredentials});

  factory MemberSignOutRequest.fromJson(Map<String, dynamic> json) =>
      MemberSignOutRequest(
        revokeAppCredentials: json['revoke_app_credentials'] == null
            ? null
            : json['revoke_app_credentials'] as bool,
      );

  final bool? revokeAppCredentials;
  Map<String, dynamic> toJson() => {
    if (revokeAppCredentials != null)
      'revoke_app_credentials': revokeAppCredentials!,
  };
}

/// A route that handles a MIME type; `type/*` matches every subtype.
class MimeRoute {
  const MimeRoute({required this.mime, required this.route});

  factory MimeRoute.fromJson(Map<String, dynamic> json) =>
      MimeRoute(mime: json['mime'] as String, route: json['route'] as String);

  final String mime;
  final String route;
  Map<String, dynamic> toJson() => {'mime': mime, 'route': route};
}

/// One item of `GET /household/modules` (design D14).
class ModuleItem {
  const ModuleItem({
    this.contentReads,
    required this.enabled,
    required this.id,
    this.name,
    this.names,
    required this.protocols,
    this.surface,
    required this.version,
  });

  factory ModuleItem.fromJson(Map<String, dynamic> json) => ModuleItem(
    contentReads: json['content_reads'] == null
        ? null
        : (json['content_reads'] as List<dynamic>)
              .map((item) => item as String)
              .toList(),
    enabled: json['enabled'] as bool,
    id: json['id'] as String,
    name: json['name'] == null ? null : json['name'] as String,
    names: json['names'] == null
        ? null
        : (json['names'] as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as String),
          ),
    protocols: (json['protocols'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    surface: json['surface'] == null
        ? null
        : (json['surface'] as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
    version: json['version'] as String,
  );

  final List<String>? contentReads;
  final bool enabled;
  final String id;
  final String? name;
  final Map<String, String>? names;
  final List<String> protocols;
  final Map<String, Object?>? surface;
  final String version;
  Map<String, dynamic> toJson() => {
    if (contentReads != null)
      'content_reads': contentReads!.map((item) => item).toList(),
    'enabled': enabled,
    'id': id,
    if (name != null) 'name': name!,
    if (names != null) 'names': names!.map((key, item) => MapEntry(key, item)),
    'protocols': protocols.map((item) => item).toList(),
    if (surface != null)
      'surface': surface!.map((key, item) => MapEntry(key, item)),
    'version': version,
  };
}

/// One version of a module that somebody asked for.
class ModulePackage {
  const ModulePackage({
    required this.actions,
    this.failure,
    this.failureDetail,
    required this.id,
    required this.lastApproved,
    this.moduleId,
    this.moduleName,
    this.notRunning,
    required this.repository,
    required this.requestedAt,
    required this.running,
    this.sha256,
    required this.state,
    required this.usedBefore,
    required this.version,
  });

  factory ModulePackage.fromJson(Map<String, dynamic> json) => ModulePackage(
    actions: (json['actions'] as List<dynamic>)
        .map(
          (item) => ModulePackageAction.fromJson(item as Map<String, dynamic>),
        )
        .toList(),
    failure: json['failure'] == null ? null : json['failure'] as String,
    failureDetail: json['failure_detail'] == null
        ? null
        : json['failure_detail'] as String,
    id: json['id'] as String,
    lastApproved: json['last_approved'] as bool,
    moduleId: json['module_id'] == null ? null : json['module_id'] as String,
    moduleName: json['module_name'] == null
        ? null
        : json['module_name'] as String,
    notRunning: json['not_running'] == null
        ? null
        : json['not_running'] as String,
    repository: json['repository'] as String,
    requestedAt: DateTime.parse(json['requested_at'] as String),
    running: json['running'] as bool,
    sha256: json['sha256'] == null ? null : json['sha256'] as String,
    state: json['state'] as String,
    usedBefore: json['used_before'] as bool,
    version: json['version'] as String,
  );

  final List<ModulePackageAction> actions;
  final String? failure;
  final String? failureDetail;
  final String id;
  final bool lastApproved;
  final String? moduleId;
  final String? moduleName;
  final String? notRunning;
  final String repository;
  final DateTime requestedAt;
  final bool running;
  final String? sha256;
  final String state;
  final bool usedBefore;
  final String version;
  Map<String, dynamic> toJson() => {
    'actions': actions.map((item) => item.toJson()).toList(),
    if (failure != null) 'failure': failure!,
    if (failureDetail != null) 'failure_detail': failureDetail!,
    'id': id,
    'last_approved': lastApproved,
    if (moduleId != null) 'module_id': moduleId!,
    if (moduleName != null) 'module_name': moduleName!,
    if (notRunning != null) 'not_running': notRunning!,
    'repository': repository,
    'requested_at': requestedAt.toUtc().toIso8601String(),
    'running': running,
    if (sha256 != null) 'sha256': sha256!,
    'state': state,
    'used_before': usedBefore,
    'version': version,
  };
}

/// What one action of a module can do.
class ModulePackageAction {
  const ModulePackageAction({
    required this.action,
    required this.asks,
    required this.description,
    required this.effect,
    required this.title,
  });

  factory ModulePackageAction.fromJson(Map<String, dynamic> json) =>
      ModulePackageAction(
        action: json['action'] as String,
        asks: json['asks'] as bool,
        description: json['description'] as String,
        effect: json['effect'] as String,
        title: json['title'] as String,
      );

  final String action;
  final bool asks;
  final String description;
  final String effect;
  final String title;
  Map<String, dynamic> toJson() => {
    'action': action,
    'asks': asks,
    'description': description,
    'effect': effect,
    'title': title,
  };
}

/// Approves the version that was shown.
class ModulePackageApproval {
  const ModulePackageApproval({required this.sha256});

  factory ModulePackageApproval.fromJson(Map<String, dynamic> json) =>
      ModulePackageApproval(sha256: json['sha256'] as String);

  final String sha256;
  Map<String, dynamic> toJson() => {'sha256': sha256};
}

/// Asks for one version of a module.
class ModulePackageRequest {
  const ModulePackageRequest({required this.repository, required this.version});

  factory ModulePackageRequest.fromJson(Map<String, dynamic> json) =>
      ModulePackageRequest(
        repository: json['repository'] as String,
        version: json['version'] as String,
      );

  final String repository;
  final String version;
  Map<String, dynamic> toJson() => {
    'repository': repository,
    'version': version,
  };
}

/// The versions of modules on this server, newest first.
class ModulePackages {
  const ModulePackages({required this.items});

  factory ModulePackages.fromJson(Map<String, dynamic> json) => ModulePackages(
    items: (json['items'] as List<dynamic>)
        .map((item) => ModulePackage.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<ModulePackage> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// The response of an accepted purge.
class ModulePurgeAccepted {
  const ModulePurgeAccepted({required this.job});

  factory ModulePurgeAccepted.fromJson(Map<String, dynamic> json) =>
      ModulePurgeAccepted(job: json['job'] as String);

  final String job;
  Map<String, dynamic> toJson() => {'job': job};
}

/// The body of `GET /household/modules`, described for the published document.
///
/// It carries the `items` of the SDK's `Page<ModuleItem>`; the list is not paginated, so
/// `next_cursor` is always null and stays out of the documented schema (a documented
/// cursor would make the generated clients offer paging over a collection that has none).
class ModulesPage {
  const ModulesPage({required this.items});

  factory ModulesPage.fromJson(Map<String, dynamic> json) => ModulesPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => ModuleItem.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<ModuleItem> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// An attachment as household admins see it.
class MountItem {
  const MountItem({
    required this.backgroundReading,
    required this.configId,
    required this.entries,
    required this.folder,
    this.heldRemovals,
    required this.id,
    this.lastScan,
    this.lastScanAt,
    this.problem,
    required this.rootChanged,
    required this.state,
  });

  factory MountItem.fromJson(Map<String, dynamic> json) => MountItem(
    backgroundReading: json['background_reading'] as bool,
    configId: json['config_id'] as String,
    entries: json['entries'] as int,
    folder: json['folder'] as String,
    heldRemovals: json['held_removals'] == null
        ? null
        : json['held_removals'] as int,
    id: json['id'] as String,
    lastScan: json['last_scan'] == null
        ? null
        : MountScan.fromJson(json['last_scan'] as Map<String, dynamic>),
    lastScanAt: json['last_scan_at'] == null
        ? null
        : json['last_scan_at'] as String,
    problem: json['problem'] == null
        ? null
        : MountProblem.fromJson(json['problem'] as String),
    rootChanged: json['root_changed'] as bool,
    state: json['state'] as String,
  );

  final bool backgroundReading;
  final String configId;
  final int entries;
  final String folder;
  final int? heldRemovals;
  final String id;
  final MountScan? lastScan;
  final String? lastScanAt;
  final MountProblem? problem;
  final bool rootChanged;
  final String state;
  Map<String, dynamic> toJson() => {
    'background_reading': backgroundReading,
    'config_id': configId,
    'entries': entries,
    'folder': folder,
    if (heldRemovals != null) 'held_removals': heldRemovals!,
    'id': id,
    if (lastScan != null) 'last_scan': lastScan!.toJson(),
    if (lastScanAt != null) 'last_scan_at': lastScanAt!,
    if (problem != null) 'problem': problem!.toJson(),
    'root_changed': rootChanged,
    'state': state,
  };
}

/// Why an attachment is `unavailable`, or its last scan incomplete, as far as the server
/// can tell; clients say what a person can do about each.
enum MountProblem {
  notAllowed('not_allowed'),
  missing('missing'),
  unreadable('unreadable'),
  empty('empty'),
  replaced('replaced'),
  serverFolder('server_folder'),
  scanFailed('scan_failed');

  const MountProblem(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static MountProblem fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown MountProblem: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// A top folder of the settings file.
class MountRoot {
  const MountRoot({required this.id, required this.path});

  factory MountRoot.fromJson(Map<String, dynamic> json) =>
      MountRoot(id: json['id'] as String, path: json['path'] as String);

  final String id;
  final String path;
  Map<String, dynamic> toJson() => {'id': id, 'path': path};
}

/// The body of `GET /api/v1/admin/files/mount-roots`.
class MountRoots {
  const MountRoots({required this.items});

  factory MountRoots.fromJson(Map<String, dynamic> json) => MountRoots(
    items: (json['items'] as List<dynamic>)
        .map((item) => MountRoot.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<MountRoot> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// What one scan did, stored as the attachment's `last_scan`.
class MountScan {
  const MountScan({
    required this.created,
    required this.deleted,
    required this.moved,
    required this.skippedInvalidNames,
    required this.skippedOtherFilesystems,
    required this.skippedSpecial,
    required this.skippedSymlinks,
    required this.skippedTooDeep,
    required this.updated,
  });

  factory MountScan.fromJson(Map<String, dynamic> json) => MountScan(
    created: json['created'] as int,
    deleted: json['deleted'] as int,
    moved: json['moved'] as int,
    skippedInvalidNames: json['skipped_invalid_names'] as int,
    skippedOtherFilesystems: json['skipped_other_filesystems'] as int,
    skippedSpecial: json['skipped_special'] as int,
    skippedSymlinks: json['skipped_symlinks'] as int,
    skippedTooDeep: json['skipped_too_deep'] as int,
    updated: json['updated'] as int,
  );

  final int created;
  final int deleted;
  final int moved;
  final int skippedInvalidNames;
  final int skippedOtherFilesystems;
  final int skippedSpecial;
  final int skippedSymlinks;
  final int skippedTooDeep;
  final int updated;
  Map<String, dynamic> toJson() => {
    'created': created,
    'deleted': deleted,
    'moved': moved,
    'skipped_invalid_names': skippedInvalidNames,
    'skipped_other_filesystems': skippedOtherFilesystems,
    'skipped_special': skippedSpecial,
    'skipped_symlinks': skippedSymlinks,
    'skipped_too_deep': skippedTooDeep,
    'updated': updated,
  };
}

/// How far Photos is with the photos and videos in mounted folders.
class MountedPhotos {
  const MountedPhotos({
    required this.total,
    required this.waiting,
    required this.waitsForRoom,
  });

  factory MountedPhotos.fromJson(Map<String, dynamic> json) => MountedPhotos(
    total: json['total'] as int,
    waiting: json['waiting'] as int,
    waitsForRoom: json['waits_for_room'] as bool,
  );

  final int total;
  final int waiting;
  final bool waitsForRoom;
  Map<String, dynamic> toJson() => {
    'total': total,
    'waiting': waiting,
    'waits_for_room': waitsForRoom,
  };
}

/// How far Music is with the songs in mounted folders.
class MountedSongs {
  const MountedSongs({required this.total, required this.waiting});

  factory MountedSongs.fromJson(Map<String, dynamic> json) => MountedSongs(
    total: json['total'] as int,
    waiting: json['waiting'] as int,
  );

  final int total;
  final int waiting;
  Map<String, dynamic> toJson() => {'total': total, 'waiting': waiting};
}

/// The body of `POST /files/{id}/note-move`.
class MoveNote {
  const MoveNote({
    this.changeLinks,
    this.dryRun,
    required this.parent,
    this.undo,
  });

  factory MoveNote.fromJson(Map<String, dynamic> json) => MoveNote(
    changeLinks: json['change_links'] == null
        ? null
        : json['change_links'] as bool,
    dryRun: json['dry_run'] == null ? null : json['dry_run'] as bool,
    parent: json['parent'] as String,
    undo: json['undo'] == null
        ? null
        : (json['undo'] as List<dynamic>)
              .map((item) => SavedNote.fromJson(item as Map<String, dynamic>))
              .toList(),
  );

  final bool? changeLinks;
  final bool? dryRun;
  final String parent;
  final List<SavedNote>? undo;
  Map<String, dynamic> toJson() => {
    if (changeLinks != null) 'change_links': changeLinks!,
    if (dryRun != null) 'dry_run': dryRun!,
    'parent': parent,
    if (undo != null) 'undo': undo!.map((item) => item.toJson()).toList(),
  };
}

class MoveTask {
  const MoveTask({required this.listId, required this.revision});

  factory MoveTask.fromJson(Map<String, dynamic> json) => MoveTask(
    listId: json['list_id'] as String,
    revision: json['revision'] as int,
  );

  final String listId;
  final int revision;
  Map<String, dynamic> toJson() => {'list_id': listId, 'revision': revision};
}

/// What a move did, or would do.
class MovedNote {
  const MovedNote({
    required this.changed,
    required this.changes,
    required this.id,
    required this.kept,
    required this.linksChecked,
    required this.notChanged,
    required this.parent,
    required this.tooManyLinks,
  });

  factory MovedNote.fromJson(Map<String, dynamic> json) => MovedNote(
    changed: json['changed'] as int,
    changes: (json['changes'] as List<dynamic>)
        .map((item) => SavedNote.fromJson(item as Map<String, dynamic>))
        .toList(),
    id: json['id'] as String,
    kept: (json['kept'] as List<dynamic>)
        .map((item) => LinkedNote.fromJson(item as Map<String, dynamic>))
        .toList(),
    linksChecked: json['links_checked'] as bool,
    notChanged: json['not_changed'] as int,
    parent: json['parent'] as String,
    tooManyLinks: json['too_many_links'] as bool,
  );

  final int changed;
  final List<SavedNote> changes;
  final String id;
  final List<LinkedNote> kept;
  final bool linksChecked;
  final int notChanged;
  final String parent;
  final bool tooManyLinks;
  Map<String, dynamic> toJson() => {
    'changed': changed,
    'changes': changes.map((item) => item.toJson()).toList(),
    'id': id,
    'kept': kept.map((item) => item.toJson()).toList(),
    'links_checked': linksChecked,
    'not_changed': notChanged,
    'parent': parent,
    'too_many_links': tooManyLinks,
  };
}

class MyExport {
  const MyExport({
    required this.account,
    required this.consentGrants,
    required this.exportedAt,
    required this.federatedIdentities,
    required this.memberships,
    required this.passkeys,
    required this.personalAccessTokens,
    required this.sessions,
    required this.tokenGrants,
  });

  factory MyExport.fromJson(Map<String, dynamic> json) => MyExport(
    account: (json['account'] as Map<String, dynamic>).map(
      (key, item) => MapEntry(key, item as Object?),
    ),
    consentGrants: (json['consent_grants'] as List<dynamic>)
        .map(
          (item) => (item as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
        )
        .toList(),
    exportedAt: json['exported_at'] as String,
    federatedIdentities: (json['federated_identities'] as List<dynamic>)
        .map(
          (item) => (item as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
        )
        .toList(),
    memberships: (json['memberships'] as List<dynamic>)
        .map(
          (item) => (item as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
        )
        .toList(),
    passkeys: (json['passkeys'] as List<dynamic>)
        .map(
          (item) => (item as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
        )
        .toList(),
    personalAccessTokens: (json['personal_access_tokens'] as List<dynamic>)
        .map(
          (item) => (item as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
        )
        .toList(),
    sessions: (json['sessions'] as List<dynamic>)
        .map(
          (item) => (item as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
        )
        .toList(),
    tokenGrants: (json['token_grants'] as List<dynamic>)
        .map(
          (item) => (item as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as Object?),
          ),
        )
        .toList(),
  );

  final Map<String, Object?> account;
  final List<Map<String, Object?>> consentGrants;
  final String exportedAt;
  final List<Map<String, Object?>> federatedIdentities;
  final List<Map<String, Object?>> memberships;
  final List<Map<String, Object?>> passkeys;
  final List<Map<String, Object?>> personalAccessTokens;
  final List<Map<String, Object?>> sessions;
  final List<Map<String, Object?>> tokenGrants;
  Map<String, dynamic> toJson() => {
    'account': account.map((key, item) => MapEntry(key, item)),
    'consent_grants': consentGrants
        .map((item) => item.map((key, item) => MapEntry(key, item)))
        .toList(),
    'exported_at': exportedAt,
    'federated_identities': federatedIdentities
        .map((item) => item.map((key, item) => MapEntry(key, item)))
        .toList(),
    'memberships': memberships
        .map((item) => item.map((key, item) => MapEntry(key, item)))
        .toList(),
    'passkeys': passkeys
        .map((item) => item.map((key, item) => MapEntry(key, item)))
        .toList(),
    'personal_access_tokens': personalAccessTokens
        .map((item) => item.map((key, item) => MapEntry(key, item)))
        .toList(),
    'sessions': sessions
        .map((item) => item.map((key, item) => MapEntry(key, item)))
        .toList(),
    'token_grants': tokenGrants
        .map((item) => item.map((key, item) => MapEntry(key, item)))
        .toList(),
  };
}

class MyHousehold {
  const MyHousehold({
    required this.current,
    required this.id,
    required this.name,
    this.restores,
    required this.role,
  });

  factory MyHousehold.fromJson(Map<String, dynamic> json) => MyHousehold(
    current: json['current'] as bool,
    id: json['id'] as String,
    name: json['name'] as String,
    restores: json['restores'] == null
        ? null
        : (json['restores'] as List<dynamic>)
              .map((item) => Restore.fromJson(item as Map<String, dynamic>))
              .toList(),
    role: json['role'] as String,
  );

  final bool current;
  final String id;
  final String name;
  final List<Restore>? restores;
  final String role;
  Map<String, dynamic> toJson() => {
    'current': current,
    'id': id,
    'name': name,
    if (restores != null)
      'restores': restores!.map((item) => item.toJson()).toList(),
    'role': role,
  };
}

class MyHouseholds {
  const MyHouseholds({required this.items, required this.nextCursor});

  factory MyHouseholds.fromJson(Map<String, dynamic> json) => MyHouseholds(
    items: (json['items'] as List<dynamic>)
        .map((item) => MyHousehold.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<MyHousehold> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

class MyPasskey {
  const MyPasskey({
    required this.createdAt,
    required this.id,
    required this.lastUsedAt,
    required this.name,
    required this.possiblyCloned,
  });

  factory MyPasskey.fromJson(Map<String, dynamic> json) => MyPasskey(
    createdAt: json['created_at'] as String,
    id: json['id'] as String,
    lastUsedAt: json['last_used_at'] == null
        ? null
        : json['last_used_at'] as String,
    name: json['name'] as String,
    possiblyCloned: json['possibly_cloned'] as bool,
  );

  final String createdAt;
  final String id;
  final String? lastUsedAt;
  final String name;
  final bool possiblyCloned;
  Map<String, dynamic> toJson() => {
    'created_at': createdAt,
    'id': id,
    'last_used_at': lastUsedAt,
    'name': name,
    'possibly_cloned': possiblyCloned,
  };
}

class MyPasskeys {
  const MyPasskeys({required this.items});

  factory MyPasskeys.fromJson(Map<String, dynamic> json) => MyPasskeys(
    items: (json['items'] as List<dynamic>)
        .map((item) => MyPasskey.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<MyPasskey> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

class MySession {
  const MySession({
    required this.accountId,
    required this.clientId,
    required this.householdId,
    required this.kind,
    required this.language,
    required this.role,
    required this.scopes,
  });

  factory MySession.fromJson(Map<String, dynamic> json) => MySession(
    accountId: json['account_id'] == null ? null : json['account_id'] as String,
    clientId: json['client_id'] == null ? null : json['client_id'] as String,
    householdId: json['household_id'] == null
        ? null
        : json['household_id'] as String,
    kind: json['kind'] as String,
    language: json['language'] == null ? null : json['language'] as String,
    role: json['role'] == null ? null : json['role'] as String,
    scopes: (json['scopes'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
  );

  final String? accountId;
  final String? clientId;
  final String? householdId;
  final String kind;
  final String? language;
  final String? role;
  final List<String> scopes;
  Map<String, dynamic> toJson() => {
    'account_id': accountId,
    'client_id': clientId,
    'household_id': householdId,
    'kind': kind,
    'language': language,
    'role': role,
    'scopes': scopes.map((item) => item).toList(),
  };
}

class MySignIn {
  const MySignIn({
    required this.client,
    required this.clientId,
    required this.createdAt,
    required this.current,
    required this.household,
    required this.householdId,
    required this.id,
    required this.ip,
    required this.lastUsedAt,
    required this.type_,
  });

  factory MySignIn.fromJson(Map<String, dynamic> json) => MySignIn(
    client: json['client'] as String,
    clientId: json['client_id'] == null ? null : json['client_id'] as String,
    createdAt: json['created_at'] as String,
    current: json['current'] as bool,
    household: json['household'] == null ? null : json['household'] as String,
    householdId: json['household_id'] == null
        ? null
        : json['household_id'] as String,
    id: json['id'] as String,
    ip: json['ip'] == null ? null : json['ip'] as String,
    lastUsedAt: json['last_used_at'] == null
        ? null
        : json['last_used_at'] as String,
    type_: json['type'] as String,
  );

  final String client;
  final String? clientId;
  final String createdAt;
  final bool current;
  final String? household;
  final String? householdId;
  final String id;
  final String? ip;
  final String? lastUsedAt;
  final String type_;
  Map<String, dynamic> toJson() => {
    'client': client,
    'client_id': clientId,
    'created_at': createdAt,
    'current': current,
    'household': household,
    'household_id': householdId,
    'id': id,
    'ip': ip,
    'last_used_at': lastUsedAt,
    'type': type_,
  };
}

class MySignIns {
  const MySignIns({required this.items, required this.nextCursor});

  factory MySignIns.fromJson(Map<String, dynamic> json) => MySignIns(
    items: (json['items'] as List<dynamic>)
        .map((item) => MySignIn.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<MySignIn> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

/// A navigation entry.
class NavEntry {
  const NavEntry({required this.icon, required this.name, this.names});

  factory NavEntry.fromJson(Map<String, dynamic> json) => NavEntry(
    icon: json['icon'] as String,
    name: json['name'] as String,
    names: json['names'] == null
        ? null
        : (json['names'] as Map<String, dynamic>).map(
            (key, item) => MapEntry(key, item as String),
          ),
  );

  final String icon;
  final String name;
  final Map<String, String>? names;
  Map<String, dynamic> toJson() => {
    'icon': icon,
    'name': name,
    if (names != null) 'names': names!.map((key, item) => MapEntry(key, item)),
  };
}

class NewHouseholdApp {
  const NewHouseholdApp({
    required this.icon,
    required this.name,
    required this.tableId,
  });

  factory NewHouseholdApp.fromJson(Map<String, dynamic> json) =>
      NewHouseholdApp(
        icon: json['icon'] as String,
        name: json['name'] as String,
        tableId: json['table_id'] as String,
      );

  final String icon;
  final String name;
  final String tableId;
  Map<String, dynamic> toJson() => {
    'icon': icon,
    'name': name,
    'table_id': tableId,
  };
}

/// The body of `POST /notebooks`: a new one by `name`, or an existing `folder`.
class NewNotebook {
  const NewNotebook({this.ensure, this.folder, this.name});

  factory NewNotebook.fromJson(Map<String, dynamic> json) => NewNotebook(
    ensure: json['ensure'] == null ? null : json['ensure'] as bool,
    folder: json['folder'] == null ? null : json['folder'] as String,
    name: json['name'] == null ? null : json['name'] as String,
  );

  final bool? ensure;
  final String? folder;
  final String? name;
  Map<String, dynamic> toJson() => {
    if (ensure != null) 'ensure': ensure!,
    if (folder != null) 'folder': folder!,
    if (name != null) 'name': name!,
  };
}

class NewTableField {
  const NewTableField({required this.kind, required this.name});

  factory NewTableField.fromJson(Map<String, dynamic> json) => NewTableField(
    kind: TableFieldKind.fromJson(json['kind'] as String),
    name: json['name'] as String,
  );

  final TableFieldKind kind;
  final String name;
  Map<String, dynamic> toJson() => {'kind': kind.toJson(), 'name': name};
}

class NewTableRow {
  const NewTableRow({required this.cells});

  factory NewTableRow.fromJson(Map<String, dynamic> json) => NewTableRow(
    cells: (json['cells'] as Map<String, dynamic>).map(
      (key, item) =>
          MapEntry(key, TableCell.fromJson(item as Map<String, dynamic>)),
    ),
  );

  final Map<String, TableCell> cells;
  Map<String, dynamic> toJson() => {
    'cells': cells.map((key, item) => MapEntry(key, item.toJson())),
  };
}

/// A tag to make.
class NewTag {
  const NewTag({this.colour, this.household, required this.name});

  factory NewTag.fromJson(Map<String, dynamic> json) => NewTag(
    colour: json['colour'] == null
        ? null
        : TagColour.fromJson(json['colour'] as String),
    household: json['household'] == null ? null : json['household'] as bool,
    name: json['name'] as String,
  );

  final TagColour? colour;
  final bool? household;
  final String name;
  Map<String, dynamic> toJson() => {
    if (colour != null) 'colour': colour!.toJson(),
    if (household != null) 'household': household!,
    'name': name,
  };
}

/// added: only the caller sees the list, until they share it. shared, also when left out: everyone in the household except guests reads and changes it.
enum NewTaskListKind {
  shared('shared'),
  added('added');

  const NewTaskListKind(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static NewTaskListKind fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown NewTaskListKind: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// The notes that link to a note.
class NoteLinks {
  const NoteLinks({required this.linkedFrom, required this.truncated});

  factory NoteLinks.fromJson(Map<String, dynamic> json) => NoteLinks(
    linkedFrom: (json['linked_from'] as List<dynamic>)
        .map((item) => LinkedNote.fromJson(item as Map<String, dynamic>))
        .toList(),
    truncated: json['truncated'] as bool,
  );

  final List<LinkedNote> linkedFrom;
  final bool truncated;
  Map<String, dynamic> toJson() => {
    'linked_from': linkedFrom.map((item) => item.toJson()).toList(),
    'truncated': truncated,
  };
}

/// A tag and how many notes hold it.
class NoteTag {
  const NoteTag({required this.notes, required this.tag});

  factory NoteTag.fromJson(Map<String, dynamic> json) =>
      NoteTag(notes: json['notes'] as int, tag: json['tag'] as String);

  final int notes;
  final String tag;
  Map<String, dynamic> toJson() => {'notes': notes, 'tag': tag};
}

/// The tags of a notebook.
class NoteTags {
  const NoteTags({required this.items, required this.truncated});

  factory NoteTags.fromJson(Map<String, dynamic> json) => NoteTags(
    items: (json['items'] as List<dynamic>)
        .map((item) => NoteTag.fromJson(item as Map<String, dynamic>))
        .toList(),
    truncated: json['truncated'] as bool,
  );

  final List<NoteTag> items;
  final bool truncated;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'truncated': truncated,
  };
}

/// A folder that opens as a notebook.
class Notebook {
  const Notebook({
    required this.canEdit,
    required this.id,
    required this.name,
    required this.own,
    required this.shared,
  });

  factory Notebook.fromJson(Map<String, dynamic> json) => Notebook(
    canEdit: json['can_edit'] as bool,
    id: json['id'] as String,
    name: json['name'] as String,
    own: json['own'] as bool,
    shared: json['shared'] as bool,
  );

  final bool canEdit;
  final String id;
  final String name;
  final bool own;
  final bool shared;
  Map<String, dynamic> toJson() => {
    'can_edit': canEdit,
    'id': id,
    'name': name,
    'own': own,
    'shared': shared,
  };
}

/// A note, or a folder inside a notebook.
class NotebookEntry {
  const NotebookEntry({
    required this.id,
    required this.kind,
    required this.modifiedAt,
    required this.name,
    required this.parent,
  });

  factory NotebookEntry.fromJson(Map<String, dynamic> json) => NotebookEntry(
    id: json['id'] as String,
    kind: json['kind'] as String,
    modifiedAt: json['modified_at'] as String,
    name: json['name'] as String,
    parent: json['parent'] as String,
  );

  final String id;
  final String kind;
  final String modifiedAt;
  final String name;
  final String parent;
  Map<String, dynamic> toJson() => {
    'id': id,
    'kind': kind,
    'modified_at': modifiedAt,
    'name': name,
    'parent': parent,
  };
}

/// One page of a notebook, in no order a person would expect.
class NotebookNotes {
  const NotebookNotes({required this.items, this.nextCursor});

  factory NotebookNotes.fromJson(Map<String, dynamic> json) => NotebookNotes(
    items: (json['items'] as List<dynamic>)
        .map((item) => NotebookEntry.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<NotebookEntry> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// The notebooks a person may open.
class Notebooks {
  const Notebooks({required this.items});

  factory Notebooks.fromJson(Map<String, dynamic> json) => Notebooks(
    items: (json['items'] as List<dynamic>)
        .map((item) => Notebook.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<Notebook> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// Who did what a notification tells of.
class NotificationActor {
  const NotificationActor({required this.id, this.name});

  factory NotificationActor.fromJson(Map<String, dynamic> json) =>
      NotificationActor(
        id: json['id'] as String,
        name: json['name'] == null ? null : json['name'] as String,
      );

  final String id;
  final String? name;
  Map<String, dynamic> toJson() => {'id': id, if (name != null) 'name': name!};
}

/// One notification.
class NotificationItem {
  const NotificationItem({
    this.actor,
    required this.body,
    required this.category,
    required this.createdAt,
    required this.id,
    required this.kind,
    this.readAt,
    this.subject,
    required this.title,
  });

  factory NotificationItem.fromJson(Map<String, dynamic> json) =>
      NotificationItem(
        actor: json['actor'] == null
            ? null
            : NotificationActor.fromJson(json['actor'] as Map<String, dynamic>),
        body: json['body'] as String,
        category: json['category'] as String,
        createdAt: json['created_at'] as String,
        id: json['id'] as String,
        kind: json['kind'] as String,
        readAt: json['read_at'] == null ? null : json['read_at'] as String,
        subject: json['subject'] == null
            ? null
            : SummaryDto.fromJson(json['subject'] as Map<String, dynamic>),
        title: json['title'] as String,
      );

  final NotificationActor? actor;
  final String body;
  final String category;
  final String createdAt;
  final String id;
  final String kind;
  final String? readAt;
  final SummaryDto? subject;
  final String title;
  Map<String, dynamic> toJson() => {
    if (actor != null) 'actor': actor!.toJson(),
    'body': body,
    'category': category,
    'created_at': createdAt,
    'id': id,
    'kind': kind,
    if (readAt != null) 'read_at': readAt!,
    if (subject != null) 'subject': subject!.toJson(),
    'title': title,
  };
}

/// One page of the inbox.
class NotificationList {
  const NotificationList({
    required this.items,
    this.nextCursor,
    required this.unreadCount,
  });

  factory NotificationList.fromJson(Map<String, dynamic> json) =>
      NotificationList(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => NotificationItem.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
        unreadCount: json['unread_count'] as int,
      );

  final List<NotificationItem> items;
  final String? nextCursor;
  final int unreadCount;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
    'unread_count': unreadCount,
  };
}

/// One resolved object, as listings show it.
class ObjectDto {
  const ObjectDto({
    required this.deepLink,
    required this.icon,
    required this.id,
    this.mime,
    this.subtitle,
    required this.title,
    required this.type_,
    required this.updatedAt,
    this.webUrl,
  });

  factory ObjectDto.fromJson(Map<String, dynamic> json) => ObjectDto(
    deepLink: json['deep_link'] as String,
    icon: json['icon'] as String,
    id: json['id'] as String,
    mime: json['mime'] == null ? null : json['mime'] as String,
    subtitle: json['subtitle'] == null ? null : json['subtitle'] as String,
    title: json['title'] as String,
    type_: json['type'] as String,
    updatedAt: json['updated_at'] as String,
    webUrl: json['web_url'] == null ? null : json['web_url'] as String,
  );

  final String deepLink;
  final String icon;
  final String id;
  final String? mime;
  final String? subtitle;
  final String title;
  final String type_;
  final String updatedAt;
  final String? webUrl;
  Map<String, dynamic> toJson() => {
    'deep_link': deepLink,
    'icon': icon,
    'id': id,
    if (mime != null) 'mime': mime!,
    if (subtitle != null) 'subtitle': subtitle!,
    'title': title,
    'type': type_,
    'updated_at': updatedAt,
    if (webUrl != null) 'web_url': webUrl!,
  };
}

/// What a person wrote about a letter. Each value may be missing.
class Paperwork {
  const Paperwork({
    this.amountMinor,
    this.currency,
    this.documentDate,
    this.supplier,
  });

  factory Paperwork.fromJson(Map<String, dynamic> json) => Paperwork(
    amountMinor: json['amount_minor'] == null
        ? null
        : json['amount_minor'] as int,
    currency: json['currency'] == null ? null : json['currency'] as String,
    documentDate: json['document_date'] == null
        ? null
        : json['document_date'] as String,
    supplier: json['supplier'] == null ? null : json['supplier'] as String,
  );

  final int? amountMinor;
  final String? currency;
  final String? documentDate;
  final String? supplier;
  Map<String, dynamic> toJson() => {
    if (amountMinor != null) 'amount_minor': amountMinor!,
    if (currency != null) 'currency': currency!,
    if (documentDate != null) 'document_date': documentDate!,
    if (supplier != null) 'supplier': supplier!,
  };
}

class PasskeyRegistration {
  const PasskeyRegistration({required this.ceremony, required this.options});

  factory PasskeyRegistration.fromJson(Map<String, dynamic> json) =>
      PasskeyRegistration(
        ceremony: json['ceremony'] as String,
        options: (json['options'] as Map<String, dynamic>).map(
          (key, item) => MapEntry(key, item as Object?),
        ),
      );

  final String ceremony;
  final Map<String, Object?> options;
  Map<String, dynamic> toJson() => {
    'ceremony': ceremony,
    'options': options.map((key, item) => MapEntry(key, item)),
  };
}

class PasskeyRegistrationFinish {
  const PasskeyRegistrationFinish({
    required this.ceremony,
    required this.credential,
    required this.name,
  });

  factory PasskeyRegistrationFinish.fromJson(Map<String, dynamic> json) =>
      PasskeyRegistrationFinish(
        ceremony: json['ceremony'] as String,
        credential: (json['credential'] as Map<String, dynamic>).map(
          (key, item) => MapEntry(key, item as Object?),
        ),
        name: json['name'] as String,
      );

  final String ceremony;
  final Map<String, Object?> credential;
  final String name;
  Map<String, dynamic> toJson() => {
    'ceremony': ceremony,
    'credential': credential.map((key, item) => MapEntry(key, item)),
    'name': name,
  };
}

class PasswordChange {
  const PasswordChange({
    required this.password,
    required this.totpCode,
    required this.totpSecret,
  });

  factory PasswordChange.fromJson(Map<String, dynamic> json) => PasswordChange(
    password: json['password'] as String,
    totpCode: json['totp_code'] as String,
    totpSecret: json['totp_secret'] as String,
  );

  final String password;
  final String totpCode;
  final String totpSecret;
  Map<String, dynamic> toJson() => {
    'password': password,
    'totp_code': totpCode,
    'totp_secret': totpSecret,
  };
}

class PersonalAccessToken {
  const PersonalAccessToken({
    required this.expiresAt,
    required this.householdId,
    required this.id,
    required this.lastUsedAt,
    required this.name,
    required this.prefix,
    required this.scopes,
  });

  factory PersonalAccessToken.fromJson(Map<String, dynamic> json) =>
      PersonalAccessToken(
        expiresAt: json['expires_at'] as String,
        householdId: json['household_id'] as String,
        id: json['id'] as String,
        lastUsedAt: json['last_used_at'] == null
            ? null
            : json['last_used_at'] as String,
        name: json['name'] as String,
        prefix: json['prefix'] as String,
        scopes: (json['scopes'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
      );

  final String expiresAt;
  final String householdId;
  final String id;
  final String? lastUsedAt;
  final String name;
  final String prefix;
  final List<String> scopes;
  Map<String, dynamic> toJson() => {
    'expires_at': expiresAt,
    'household_id': householdId,
    'id': id,
    'last_used_at': lastUsedAt,
    'name': name,
    'prefix': prefix,
    'scopes': scopes.map((item) => item).toList(),
  };
}

class PersonalAccessTokenRequest {
  const PersonalAccessTokenRequest({
    this.expiresInDays,
    required this.name,
    this.scopes,
  });

  factory PersonalAccessTokenRequest.fromJson(Map<String, dynamic> json) =>
      PersonalAccessTokenRequest(
        expiresInDays: json['expires_in_days'] == null
            ? null
            : json['expires_in_days'] as int,
        name: json['name'] as String,
        scopes: json['scopes'] == null
            ? null
            : (json['scopes'] as List<dynamic>)
                  .map((item) => item as String)
                  .toList(),
      );

  final int? expiresInDays;
  final String name;
  final List<String>? scopes;
  Map<String, dynamic> toJson() => {
    if (expiresInDays != null) 'expires_in_days': expiresInDays!,
    'name': name,
    if (scopes != null) 'scopes': scopes!.map((item) => item).toList(),
  };
}

class PersonalAccessTokens {
  const PersonalAccessTokens({required this.items, required this.nextCursor});

  factory PersonalAccessTokens.fromJson(Map<String, dynamic> json) =>
      PersonalAccessTokens(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) =>
                  PersonalAccessToken.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<PersonalAccessToken> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

/// Photos to add to an album, by global id.
class PhotosAddAssets {
  const PhotosAddAssets({this.assets});

  factory PhotosAddAssets.fromJson(Map<String, dynamic> json) =>
      PhotosAddAssets(
        assets: json['assets'] == null
            ? null
            : (json['assets'] as List<dynamic>)
                  .map((item) => item as String)
                  .toList(),
      );

  final List<String>? assets;
  Map<String, dynamic> toJson() => {
    if (assets != null) 'assets': assets!.map((item) => item).toList(),
  };
}

/// What an add did, in the order the request named the ids.
class PhotosAddedAssets {
  const PhotosAddedAssets({required this.added, required this.skipped});

  factory PhotosAddedAssets.fromJson(Map<String, dynamic> json) =>
      PhotosAddedAssets(
        added: (json['added'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        skipped: (json['skipped'] as List<dynamic>)
            .map(
              (item) =>
                  PhotosSkippedAsset.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<String> added;
  final List<PhotosSkippedAsset> skipped;
  Map<String, dynamic> toJson() => {
    'added': added.map((item) => item).toList(),
    'skipped': skipped.map((item) => item.toJson()).toList(),
  };
}

/// An album as the caller sees it.
class PhotosAlbum {
  const PhotosAlbum({
    this.audience,
    this.cover,
    this.coverChosen,
    required this.createdAt,
    required this.description,
    required this.id,
    this.notShownToOthers,
    this.owner,
    this.readAt,
    required this.revision,
    required this.role,
    required this.sort,
    required this.title,
    required this.updatedAt,
    this.etag,
  });

  factory PhotosAlbum.fromJson(Map<String, dynamic> json) => PhotosAlbum(
    audience: json['audience'] == null
        ? null
        : PhotosAlbumAudience.fromJson(
            json['audience'] as Map<String, dynamic>,
          ),
    cover: json['cover'] == null ? null : json['cover'] as String,
    coverChosen: json['cover_chosen'] == null
        ? null
        : json['cover_chosen'] as bool,
    createdAt: DateTime.parse(json['created_at'] as String),
    description: json['description'] as String,
    id: json['id'] as String,
    notShownToOthers: json['not_shown_to_others'] == null
        ? null
        : json['not_shown_to_others'] as int,
    owner: json['owner'] == null ? null : json['owner'] as String,
    readAt: json['read_at'] == null
        ? null
        : DateTime.parse(json['read_at'] as String),
    revision: json['revision'] as int,
    role: json['role'] as String,
    sort: json['sort'] as String,
    title: json['title'] as String,
    updatedAt: DateTime.parse(json['updated_at'] as String),
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final PhotosAlbumAudience? audience;
  final String? cover;
  final bool? coverChosen;
  final DateTime createdAt;
  final String description;
  final String id;
  final int? notShownToOthers;
  final String? owner;
  final DateTime? readAt;
  final int revision;
  final String role;
  final String sort;
  final String title;
  final DateTime updatedAt;
  final String? etag;
  Map<String, dynamic> toJson() => {
    if (audience != null) 'audience': audience!.toJson(),
    if (cover != null) 'cover': cover!,
    if (coverChosen != null) 'cover_chosen': coverChosen!,
    'created_at': createdAt.toUtc().toIso8601String(),
    'description': description,
    'id': id,
    if (notShownToOthers != null) 'not_shown_to_others': notShownToOthers!,
    if (owner != null) 'owner': owner!,
    if (readAt != null) 'read_at': readAt!.toUtc().toIso8601String(),
    'revision': revision,
    'role': role,
    'sort': sort,
    'title': title,
    'updated_at': updatedAt.toUtc().toIso8601String(),
  };
}

/// One page of the photos of an album.
class PhotosAlbumAssetPage {
  const PhotosAlbumAssetPage({
    required this.items,
    this.nextCursor,
    this.totals,
  });

  factory PhotosAlbumAssetPage.fromJson(
    Map<String, dynamic> json,
  ) => PhotosAlbumAssetPage(
    items: (json['items'] as List<dynamic>)
        .map(
          (item) =>
              PhotosTimelineBucketItem.fromJson(item as Map<String, dynamic>),
        )
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
    totals: json['totals'] == null
        ? null
        : PhotosAlbumTotals.fromJson(json['totals'] as Map<String, dynamic>),
  );

  final List<PhotosTimelineBucketItem> items;
  final String? nextCursor;
  final PhotosAlbumTotals? totals;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
    if (totals != null) 'totals': totals!.toJson(),
  };
}

/// Who can view an album.
class PhotosAlbumAudience {
  const PhotosAlbumAudience({required this.accounts, required this.everyone});

  factory PhotosAlbumAudience.fromJson(Map<String, dynamic> json) =>
      PhotosAlbumAudience(
        accounts: (json['accounts'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        everyone: json['everyone'] as bool,
      );

  final List<String> accounts;
  final bool everyone;
  Map<String, dynamic> toJson() => {
    'accounts': accounts.map((item) => item).toList(),
    'everyone': everyone,
  };
}

/// One page of the caller's albums.
class PhotosAlbumPage {
  const PhotosAlbumPage({required this.items, this.nextCursor});

  factory PhotosAlbumPage.fromJson(Map<String, dynamic> json) =>
      PhotosAlbumPage(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) =>
                  PhotosAlbumSummary.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<PhotosAlbumSummary> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

class PhotosAlbumPending {
  const PhotosAlbumPending({required this.pending});

  factory PhotosAlbumPending.fromJson(Map<String, dynamic> json) =>
      PhotosAlbumPending(pending: json['pending'] as bool);

  final bool pending;
  Map<String, dynamic> toJson() => {'pending': pending};
}

/// What `POST /albums/{id}/seen` takes.
class PhotosAlbumSeen {
  const PhotosAlbumSeen({required this.through});

  factory PhotosAlbumSeen.fromJson(Map<String, dynamic> json) =>
      PhotosAlbumSeen(through: DateTime.parse(json['through'] as String));

  final DateTime through;
  Map<String, dynamic> toJson() => {
    'through': through.toUtc().toIso8601String(),
  };
}

class PhotosAlbumSuggestion {
  const PhotosAlbumSuggestion({required this.album, required this.expiresAt});

  factory PhotosAlbumSuggestion.fromJson(Map<String, dynamic> json) =>
      PhotosAlbumSuggestion(
        album: json['album'] as String,
        expiresAt: DateTime.parse(json['expires_at'] as String),
      );

  final String album;
  final DateTime expiresAt;
  Map<String, dynamic> toJson() => {
    'album': album,
    'expires_at': expiresAt.toUtc().toIso8601String(),
  };
}

/// One album in a list.
class PhotosAlbumSummary {
  const PhotosAlbumSummary({
    required this.count,
    this.cover,
    required this.description,
    required this.id,
    this.neverOpened,
    this.newCount,
    this.owner,
    required this.role,
    required this.shared,
    required this.title,
    required this.updatedAt,
  });

  factory PhotosAlbumSummary.fromJson(Map<String, dynamic> json) =>
      PhotosAlbumSummary(
        count: json['count'] as int,
        cover: json['cover'] == null ? null : json['cover'] as String,
        description: json['description'] as String,
        id: json['id'] as String,
        neverOpened: json['never_opened'] == null
            ? null
            : json['never_opened'] as bool,
        newCount: json['new_count'] == null ? null : json['new_count'] as int,
        owner: json['owner'] == null ? null : json['owner'] as String,
        role: json['role'] as String,
        shared: json['shared'] as bool,
        title: json['title'] as String,
        updatedAt: DateTime.parse(json['updated_at'] as String),
      );

  final int count;
  final String? cover;
  final String description;
  final String id;
  final bool? neverOpened;
  final int? newCount;
  final String? owner;
  final String role;
  final bool shared;
  final String title;
  final DateTime updatedAt;
  Map<String, dynamic> toJson() => {
    'count': count,
    if (cover != null) 'cover': cover!,
    'description': description,
    'id': id,
    if (neverOpened != null) 'never_opened': neverOpened!,
    if (newCount != null) 'new_count': newCount!,
    if (owner != null) 'owner': owner!,
    'role': role,
    'shared': shared,
    'title': title,
    'updated_at': updatedAt.toUtc().toIso8601String(),
  };
}

/// What an album's list shows its caller, over all of its pages.
class PhotosAlbumTotals {
  const PhotosAlbumTotals({
    this.firstTaken,
    this.lastTaken,
    required this.neverOpened,
    required this.new_,
    this.newSince,
    required this.photos,
    required this.videos,
  });

  factory PhotosAlbumTotals.fromJson(
    Map<String, dynamic> json,
  ) => PhotosAlbumTotals(
    firstTaken: json['first_taken'] == null
        ? null
        : json['first_taken'] as String,
    lastTaken: json['last_taken'] == null ? null : json['last_taken'] as String,
    neverOpened: json['never_opened'] as bool,
    new_: json['new'] as int,
    newSince: json['new_since'] == null ? null : json['new_since'] as String,
    photos: json['photos'] as int,
    videos: json['videos'] as int,
  );

  final String? firstTaken;
  final String? lastTaken;
  final bool neverOpened;
  final int new_;
  final String? newSince;
  final int photos;
  final int videos;
  Map<String, dynamic> toJson() => {
    if (firstTaken != null) 'first_taken': firstTaken!,
    if (lastTaken != null) 'last_taken': lastTaken!,
    'never_opened': neverOpened,
    'new': new_,
    if (newSince != null) 'new_since': newSince!,
    'photos': photos,
    'videos': videos,
  };
}

/// One asset as its reader may see it. Fields a caller may not see are absent, not null.
class PhotosAsset {
  const PhotosAsset({
    required this.accountState,
    required this.camera,
    this.description,
    this.durationMs,
    required this.fileName,
    this.filePath,
    this.folderPath,
    required this.hasMotion,
    this.height,
    required this.id,
    required this.kind,
    this.location,
    required this.mediaType,
    this.place,
    this.rating,
    required this.revision,
    this.seenByOthers,
    required this.size,
    this.source,
    required this.sources,
    required this.state,
    required this.takenAt,
    required this.takenLocal,
    this.thumbhash,
    this.tzOffsetMin,
    this.width,
  });

  factory PhotosAsset.fromJson(Map<String, dynamic> json) => PhotosAsset(
    accountState: PhotosAssetAccountState.fromJson(
      json['account_state'] as Map<String, dynamic>,
    ),
    camera: PhotosAssetCamera.fromJson(json['camera'] as Map<String, dynamic>),
    description: json['description'] == null
        ? null
        : json['description'] as String,
    durationMs: json['duration_ms'] == null ? null : json['duration_ms'] as int,
    fileName: json['file_name'] as String,
    filePath: json['file_path'] == null ? null : json['file_path'] as String,
    folderPath: json['folder_path'] == null
        ? null
        : json['folder_path'] as String,
    hasMotion: json['has_motion'] as bool,
    height: json['height'] == null ? null : json['height'] as int,
    id: json['id'] as String,
    kind: json['kind'] as String,
    location: json['location'] == null
        ? null
        : PhotosAssetLocation.fromJson(
            json['location'] as Map<String, dynamic>,
          ),
    mediaType: json['media_type'] as String,
    place: json['place'] == null
        ? null
        : PhotosAssetPlace.fromJson(json['place'] as Map<String, dynamic>),
    rating: json['rating'] == null ? null : json['rating'] as int,
    revision: json['revision'] as int,
    seenByOthers: json['seen_by_others'] == null
        ? null
        : json['seen_by_others'] as bool,
    size: json['size'] as int,
    source: json['source'] == null
        ? null
        : PhotosAssetSource.fromJson(json['source'] as Map<String, dynamic>),
    sources: PhotosAssetSources.fromJson(
      json['sources'] as Map<String, dynamic>,
    ),
    state: json['state'] as String,
    takenAt: json['taken_at'] as String,
    takenLocal: json['taken_local'] as String,
    thumbhash: json['thumbhash'] == null ? null : json['thumbhash'] as String,
    tzOffsetMin: json['tz_offset_min'] == null
        ? null
        : json['tz_offset_min'] as int,
    width: json['width'] == null ? null : json['width'] as int,
  );

  final PhotosAssetAccountState accountState;
  final PhotosAssetCamera camera;
  final String? description;
  final int? durationMs;
  final String fileName;
  final String? filePath;
  final String? folderPath;
  final bool hasMotion;
  final int? height;
  final String id;
  final String kind;
  final PhotosAssetLocation? location;
  final String mediaType;
  final PhotosAssetPlace? place;
  final int? rating;
  final int revision;
  final bool? seenByOthers;
  final int size;
  final PhotosAssetSource? source;
  final PhotosAssetSources sources;
  final String state;
  final String takenAt;
  final String takenLocal;
  final String? thumbhash;
  final int? tzOffsetMin;
  final int? width;
  Map<String, dynamic> toJson() => {
    'account_state': accountState.toJson(),
    'camera': camera.toJson(),
    if (description != null) 'description': description!,
    if (durationMs != null) 'duration_ms': durationMs!,
    'file_name': fileName,
    if (filePath != null) 'file_path': filePath!,
    if (folderPath != null) 'folder_path': folderPath!,
    'has_motion': hasMotion,
    if (height != null) 'height': height!,
    'id': id,
    'kind': kind,
    if (location != null) 'location': location!.toJson(),
    'media_type': mediaType,
    if (place != null) 'place': place!.toJson(),
    if (rating != null) 'rating': rating!,
    'revision': revision,
    if (seenByOthers != null) 'seen_by_others': seenByOthers!,
    'size': size,
    if (source != null) 'source': source!.toJson(),
    'sources': sources.toJson(),
    'state': state,
    'taken_at': takenAt,
    'taken_local': takenLocal,
    if (thumbhash != null) 'thumbhash': thumbhash!,
    if (tzOffsetMin != null) 'tz_offset_min': tzOffsetMin!,
    if (width != null) 'width': width!,
  };
}

class PhotosAssetAccountState {
  const PhotosAssetAccountState({
    required this.archived,
    required this.favourite,
    required this.hidden,
  });

  factory PhotosAssetAccountState.fromJson(Map<String, dynamic> json) =>
      PhotosAssetAccountState(
        archived: json['archived'] as bool,
        favourite: json['favourite'] as bool,
        hidden: json['hidden'] as bool,
      );

  final bool archived;
  final bool favourite;
  final bool hidden;
  Map<String, dynamic> toJson() => {
    'archived': archived,
    'favourite': favourite,
    'hidden': hidden,
  };
}

class PhotosAssetCamera {
  const PhotosAssetCamera({
    this.exposureS,
    this.fNumber,
    this.focalMm,
    this.iso,
    this.lens,
    this.make,
    this.model,
  });

  factory PhotosAssetCamera.fromJson(Map<String, dynamic> json) =>
      PhotosAssetCamera(
        exposureS: json['exposure_s'] == null
            ? null
            : json['exposure_s'] as double,
        fNumber: json['f_number'] == null ? null : json['f_number'] as double,
        focalMm: json['focal_mm'] == null ? null : json['focal_mm'] as double,
        iso: json['iso'] == null ? null : json['iso'] as int,
        lens: json['lens'] == null ? null : json['lens'] as String,
        make: json['make'] == null ? null : json['make'] as String,
        model: json['model'] == null ? null : json['model'] as String,
      );

  final double? exposureS;
  final double? fNumber;
  final double? focalMm;
  final int? iso;
  final String? lens;
  final String? make;
  final String? model;
  Map<String, dynamic> toJson() => {
    if (exposureS != null) 'exposure_s': exposureS!,
    if (fNumber != null) 'f_number': fNumber!,
    if (focalMm != null) 'focal_mm': focalMm!,
    if (iso != null) 'iso': iso!,
    if (lens != null) 'lens': lens!,
    if (make != null) 'make': make!,
    if (model != null) 'model': model!,
  };
}

/// A face in a photo.
class PhotosAssetFace {
  const PhotosAssetFace({required this.box, required this.id, this.person});

  factory PhotosAssetFace.fromJson(Map<String, dynamic> json) =>
      PhotosAssetFace(
        box: PhotosFaceBox.fromJson(json['box'] as Map<String, dynamic>),
        id: json['id'] as String,
        person: json['person'] == null
            ? null
            : PhotosFaceOwner.fromJson(json['person'] as Map<String, dynamic>),
      );

  final PhotosFaceBox box;
  final String id;
  final PhotosFaceOwner? person;
  Map<String, dynamic> toJson() => {
    'box': box.toJson(),
    'id': id,
    if (person != null) 'person': person!.toJson(),
  };
}

/// The faces in a photo.
class PhotosAssetFaces {
  const PhotosAssetFaces({required this.items});

  factory PhotosAssetFaces.fromJson(Map<String, dynamic> json) =>
      PhotosAssetFaces(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => PhotosAssetFace.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<PhotosAssetFace> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

class PhotosAssetLocation {
  const PhotosAssetLocation({
    this.altitude,
    required this.latitude,
    required this.longitude,
  });

  factory PhotosAssetLocation.fromJson(Map<String, dynamic> json) =>
      PhotosAssetLocation(
        altitude: json['altitude'] == null ? null : json['altitude'] as double,
        latitude: json['latitude'] as double,
        longitude: json['longitude'] as double,
      );

  final double? altitude;
  final double latitude;
  final double longitude;
  Map<String, dynamic> toJson() => {
    if (altitude != null) 'altitude': altitude!,
    'latitude': latitude,
    'longitude': longitude,
  };
}

class PhotosAssetPlace {
  const PhotosAssetPlace({
    this.city,
    this.country,
    this.countryName,
    this.region,
  });

  factory PhotosAssetPlace.fromJson(Map<String, dynamic> json) =>
      PhotosAssetPlace(
        city: json['city'] == null ? null : json['city'] as String,
        country: json['country'] == null ? null : json['country'] as String,
        countryName: json['country_name'] == null
            ? null
            : json['country_name'] as String,
        region: json['region'] == null ? null : json['region'] as String,
      );

  final String? city;
  final String? country;
  final String? countryName;
  final String? region;
  Map<String, dynamic> toJson() => {
    if (city != null) 'city': city!,
    if (country != null) 'country': country!,
    if (countryName != null) 'country_name': countryName!,
    if (region != null) 'region': region!,
  };
}

class PhotosAssetSource {
  const PhotosAssetSource({required this.file});

  factory PhotosAssetSource.fromJson(Map<String, dynamic> json) =>
      PhotosAssetSource(file: json['file'] as String);

  final String file;
  Map<String, dynamic> toJson() => {'file': file};
}

/// Where each value comes from.
class PhotosAssetSources {
  const PhotosAssetSources({
    this.description,
    this.location,
    required this.taken,
  });

  factory PhotosAssetSources.fromJson(Map<String, dynamic> json) =>
      PhotosAssetSources(
        description: json['description'] == null
            ? null
            : json['description'] as String,
        location: json['location'] == null ? null : json['location'] as String,
        taken: json['taken'] as String,
      );

  final String? description;
  final String? location;
  final String taken;
  Map<String, dynamic> toJson() => {
    if (description != null) 'description': description!,
    if (location != null) 'location': location!,
    'taken': taken,
  };
}

/// Whose face it is.
class PhotosAssignFace {
  const PhotosAssignFace({this.name, required this.person});

  factory PhotosAssignFace.fromJson(Map<String, dynamic> json) =>
      PhotosAssignFace(
        name: json['name'] == null ? null : json['name'] as String,
        person: json['person'] == null ? null : json['person'] as String,
      );

  final String? name;
  final String? person;
  Map<String, dynamic> toJson() => {
    if (name != null) 'name': name!,
    'person': person,
  };
}

/// What is coming, and where to get it.
class PhotosDownload {
  const PhotosDownload({
    required this.bytes,
    required this.download,
    required this.items,
    required this.name,
  });

  factory PhotosDownload.fromJson(Map<String, dynamic> json) => PhotosDownload(
    bytes: json['bytes'] as int,
    download: json['download'] as String,
    items: json['items'] as int,
    name: json['name'] as String,
  );

  final int bytes;
  final String download;
  final int items;
  final String name;
  Map<String, dynamic> toJson() => {
    'bytes': bytes,
    'download': download,
    'items': items,
    'name': name,
  };
}

/// What to download: photos or an album, not both.
class PhotosDownloadRequest {
  const PhotosDownloadRequest({this.album, this.assets});

  factory PhotosDownloadRequest.fromJson(Map<String, dynamic> json) =>
      PhotosDownloadRequest(
        album: json['album'] == null ? null : json['album'] as String,
        assets: json['assets'] == null
            ? null
            : (json['assets'] as List<dynamic>)
                  .map((item) => item as String)
                  .toList(),
      );

  final String? album;
  final List<String>? assets;
  Map<String, dynamic> toJson() => {
    if (album != null) 'album': album!,
    if (assets != null) 'assets': assets!.map((item) => item).toList(),
  };
}

/// The place of a face as parts of the upright picture, from 0 to 1.
class PhotosFaceBox {
  const PhotosFaceBox({
    required this.height,
    required this.width,
    required this.x,
    required this.y,
  });

  factory PhotosFaceBox.fromJson(Map<String, dynamic> json) => PhotosFaceBox(
    height: json['height'] as double,
    width: json['width'] as double,
    x: json['x'] as double,
    y: json['y'] as double,
  );

  final double height;
  final double width;
  final double x;
  final double y;
  Map<String, dynamic> toJson() => {
    'height': height,
    'width': width,
    'x': x,
    'y': y,
  };
}

/// What is stored about faces, also while it is switched off.
enum PhotosFaceData {
  none('none'),
  stored('stored'),
  deleting('deleting');

  const PhotosFaceData(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static PhotosFaceData fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown PhotosFaceData: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// A face and where it is.
class PhotosFaceInPhoto {
  const PhotosFaceInPhoto({
    required this.asset,
    required this.box,
    required this.face,
  });

  factory PhotosFaceInPhoto.fromJson(Map<String, dynamic> json) =>
      PhotosFaceInPhoto(
        asset: json['asset'] as String,
        box: PhotosFaceBox.fromJson(json['box'] as Map<String, dynamic>),
        face: json['face'] as String,
      );

  final String asset;
  final PhotosFaceBox box;
  final String face;
  Map<String, dynamic> toJson() => {
    'asset': asset,
    'box': box.toJson(),
    'face': face,
  };
}

/// Whose face it is.
class PhotosFaceOwner {
  const PhotosFaceOwner({required this.id, this.name});

  factory PhotosFaceOwner.fromJson(Map<String, dynamic> json) =>
      PhotosFaceOwner(
        id: json['id'] as String,
        name: json['name'] == null ? null : json['name'] as String,
      );

  final String id;
  final String? name;
  Map<String, dynamic> toJson() => {'id': id, if (name != null) 'name': name!};
}

/// Finding the people in photos.
class PhotosFaces {
  const PhotosFaces({this.data, required this.enabled});

  factory PhotosFaces.fromJson(Map<String, dynamic> json) => PhotosFaces(
    data: json['data'] == null
        ? null
        : PhotosFaceData.fromJson(json['data'] as String),
    enabled: json['enabled'] as bool,
  );

  final PhotosFaceData? data;
  final bool enabled;
  Map<String, dynamic> toJson() => {
    if (data != null) 'data': data!.toJson(),
    'enabled': enabled,
  };
}

/// The deletion that was asked for.
class PhotosFacesDeletion {
  const PhotosFacesDeletion({required this.job});

  factory PhotosFacesDeletion.fromJson(Map<String, dynamic> json) =>
      PhotosFacesDeletion(job: json['job'] as String);

  final String job;
  Map<String, dynamic> toJson() => {'job': job};
}

/// What reads the photos, so that they are found by what they show.
class PhotosIntelligence {
  const PhotosIntelligence({this.faces, required this.semantic, this.worker});

  factory PhotosIntelligence.fromJson(Map<String, dynamic> json) =>
      PhotosIntelligence(
        faces: json['faces'] == null
            ? null
            : PhotosFaces.fromJson(json['faces'] as Map<String, dynamic>),
        semantic: PhotosSemantic.fromJson(
          json['semantic'] as Map<String, dynamic>,
        ),
        worker: json['worker'] == null
            ? null
            : PhotosWorker.fromJson(json['worker'] as Map<String, dynamic>),
      );

  final PhotosFaces? faces;
  final PhotosSemantic semantic;
  final PhotosWorker? worker;
  Map<String, dynamic> toJson() => {
    if (faces != null) 'faces': faces!.toJson(),
    'semantic': semantic.toJson(),
    if (worker != null) 'worker': worker!.toJson(),
  };
}

/// A shared album whose owner left, as a household owner sees it.
class PhotosLeftBehindAlbum {
  const PhotosLeftBehindAlbum({
    required this.everyoneInHousehold,
    required this.id,
    required this.leftBy,
    this.people,
    required this.title,
  });

  factory PhotosLeftBehindAlbum.fromJson(Map<String, dynamic> json) =>
      PhotosLeftBehindAlbum(
        everyoneInHousehold: json['everyone_in_household'] as bool,
        id: json['id'] as String,
        leftBy: json['left_by'] as String,
        people: json['people'] == null ? null : json['people'] as int,
        title: json['title'] as String,
      );

  final bool everyoneInHousehold;
  final String id;
  final String leftBy;
  final int? people;
  final String title;
  Map<String, dynamic> toJson() => {
    'everyone_in_household': everyoneInHousehold,
    'id': id,
    'left_by': leftBy,
    if (people != null) 'people': people!,
    'title': title,
  };
}

/// One page of the shared albums whose owner left.
class PhotosLeftBehindPage {
  const PhotosLeftBehindPage({required this.items, this.nextCursor});

  factory PhotosLeftBehindPage.fromJson(Map<String, dynamic> json) =>
      PhotosLeftBehindPage(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) =>
                  PhotosLeftBehindAlbum.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<PhotosLeftBehindAlbum> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// What `GET /assets/{id}` answers a share link instead of `PhotosAsset`: enough to show the
/// picture and nothing else, so a new field there never reaches a link.
class PhotosLinkAsset {
  const PhotosLinkAsset({
    this.height,
    required this.id,
    required this.kind,
    required this.state,
    this.width,
  });

  factory PhotosLinkAsset.fromJson(Map<String, dynamic> json) =>
      PhotosLinkAsset(
        height: json['height'] == null ? null : json['height'] as int,
        id: json['id'] as String,
        kind: json['kind'] as String,
        state: json['state'] as String,
        width: json['width'] == null ? null : json['width'] as int,
      );

  final int? height;
  final String id;
  final String kind;
  final String state;
  final int? width;
  Map<String, dynamic> toJson() => {
    if (height != null) 'height': height!,
    'id': id,
    'kind': kind,
    'state': state,
    if (width != null) 'width': width!,
  };
}

/// The hashes a device asks about.
class PhotosLookupRequest {
  const PhotosLookupRequest({required this.blake3});

  factory PhotosLookupRequest.fromJson(Map<String, dynamic> json) =>
      PhotosLookupRequest(
        blake3: (json['blake3'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
      );

  final List<String> blake3;
  Map<String, dynamic> toJson() => {
    'blake3': blake3.map((item) => item).toList(),
  };
}

/// The library assets that hold the asked-for content.
class PhotosLookupResult {
  const PhotosLookupResult({required this.found, required this.own});

  factory PhotosLookupResult.fromJson(Map<String, dynamic> json) =>
      PhotosLookupResult(
        found: (json['found'] as Map<String, dynamic>).map(
          (key, item) => MapEntry(key, item as String),
        ),
        own: (json['own'] as Map<String, dynamic>).map(
          (key, item) => MapEntry(key, item as String),
        ),
      );

  final Map<String, String> found;
  final Map<String, String> own;
  Map<String, dynamic> toJson() => {
    'found': found.map((key, item) => MapEntry(key, item)),
    'own': own.map((key, item) => MapEntry(key, item)),
  };
}

/// Photos that were taken near each other.
class PhotosMapCluster {
  const PhotosMapCluster({
    required this.area,
    required this.count,
    required this.cover,
    required this.latitude,
    required this.longitude,
    this.place,
  });

  factory PhotosMapCluster.fromJson(Map<String, dynamic> json) =>
      PhotosMapCluster(
        area: json['area'] as String,
        count: json['count'] as int,
        cover: PhotosMapCover.fromJson(json['cover'] as Map<String, dynamic>),
        latitude: json['latitude'] as double,
        longitude: json['longitude'] as double,
        place: json['place'] == null
            ? null
            : PhotosAssetPlace.fromJson(json['place'] as Map<String, dynamic>),
      );

  final String area;
  final int count;
  final PhotosMapCover cover;
  final double latitude;
  final double longitude;
  final PhotosAssetPlace? place;
  Map<String, dynamic> toJson() => {
    'area': area,
    'count': count,
    'cover': cover.toJson(),
    'latitude': latitude,
    'longitude': longitude,
    if (place != null) 'place': place!.toJson(),
  };
}

/// The photos in a box of the map, grouped by where they were taken.
class PhotosMapClusters {
  const PhotosMapClusters({required this.clusters});

  factory PhotosMapClusters.fromJson(Map<String, dynamic> json) =>
      PhotosMapClusters(
        clusters: (json['clusters'] as List<dynamic>)
            .map(
              (item) => PhotosMapCluster.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<PhotosMapCluster> clusters;
  Map<String, dynamic> toJson() => {
    'clusters': clusters.map((item) => item.toJson()).toList(),
  };
}

/// The newest photo of a cluster.
class PhotosMapCover {
  const PhotosMapCover({required this.id, required this.thumbV});

  factory PhotosMapCover.fromJson(Map<String, dynamic> json) => PhotosMapCover(
    id: json['id'] as String,
    thumbV: json['thumb_v'] as String,
  );

  final String id;
  final String thumbV;
  Map<String, dynamic> toJson() => {'id': id, 'thumb_v': thumbV};
}

/// Who is the same person.
class PhotosMergePersons {
  const PhotosMergePersons({required this.sources});

  factory PhotosMergePersons.fromJson(Map<String, dynamic> json) =>
      PhotosMergePersons(
        sources: (json['sources'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
      );

  final List<String> sources;
  Map<String, dynamic> toJson() => {
    'sources': sources.map((item) => item).toList(),
  };
}

/// A new album as its owner describes it.
class PhotosNewAlbum {
  const PhotosNewAlbum({this.description, required this.title});

  factory PhotosNewAlbum.fromJson(Map<String, dynamic> json) => PhotosNewAlbum(
    description: json['description'] == null
        ? null
        : json['description'] as String,
    title: json['title'] as String,
  );

  final String? description;
  final String title;
  Map<String, dynamic> toJson() => {
    if (description != null) 'description': description!,
    'title': title,
  };
}

/// Someone whose face is in photos.
class PhotosPerson {
  const PhotosPerson({
    required this.cover,
    required this.hidden,
    required this.id,
    this.name,
    required this.revision,
    this.etag,
  });

  factory PhotosPerson.fromJson(Map<String, dynamic> json) => PhotosPerson(
    cover: PhotosFaceInPhoto.fromJson(json['cover'] as Map<String, dynamic>),
    hidden: json['hidden'] as bool,
    id: json['id'] as String,
    name: json['name'] == null ? null : json['name'] as String,
    revision: json['revision'] as int,
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final PhotosFaceInPhoto cover;
  final bool hidden;
  final String id;
  final String? name;
  final int revision;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'cover': cover.toJson(),
    'hidden': hidden,
    'id': id,
    if (name != null) 'name': name!,
    'revision': revision,
  };
}

/// A face of a person.
class PhotosPersonFace {
  const PhotosPersonFace({
    required this.asset,
    required this.assignment,
    required this.box,
    required this.id,
  });

  factory PhotosPersonFace.fromJson(Map<String, dynamic> json) =>
      PhotosPersonFace(
        asset: json['asset'] as String,
        assignment: json['assignment'] as String,
        box: PhotosFaceBox.fromJson(json['box'] as Map<String, dynamic>),
        id: json['id'] as String,
      );

  final String asset;
  final String assignment;
  final PhotosFaceBox box;
  final String id;
  Map<String, dynamic> toJson() => {
    'asset': asset,
    'assignment': assignment,
    'box': box.toJson(),
    'id': id,
  };
}

/// One page of the faces of a person.
class PhotosPersonFacePage {
  const PhotosPersonFacePage({required this.items, this.nextCursor});

  factory PhotosPersonFacePage.fromJson(Map<String, dynamic> json) =>
      PhotosPersonFacePage(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => PhotosPersonFace.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<PhotosPersonFace> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// One page of people.
class PhotosPersonPage {
  const PhotosPersonPage({required this.items, this.nextCursor});

  factory PhotosPersonPage.fromJson(Map<String, dynamic> json) =>
      PhotosPersonPage(
        items: (json['items'] as List<dynamic>)
            .map((item) => PhotosPerson.fromJson(item as Map<String, dynamic>))
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<PhotosPerson> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// Resource counts for the selected, accessible media. A completed scan can still have failures.
class PhotosPhoneBackup {
  const PhotosPhoneBackup({
    required this.completed,
    required this.deviceId,
    required this.done,
    required this.failed,
    this.lastCompletedMs,
    required this.observedMs,
    required this.queued,
    required this.skipped,
    required this.unreadShared,
  });

  factory PhotosPhoneBackup.fromJson(Map<String, dynamic> json) =>
      PhotosPhoneBackup(
        completed: json['completed'] as bool,
        deviceId: json['device_id'] as String,
        done: json['done'] as int,
        failed: json['failed'] as int,
        lastCompletedMs: json['last_completed_ms'] == null
            ? null
            : json['last_completed_ms'] as int,
        observedMs: json['observed_ms'] as int,
        queued: json['queued'] as int,
        skipped: json['skipped'] as int,
        unreadShared: json['unread_shared'] as int,
      );

  final bool completed;
  final String deviceId;
  final int done;
  final int failed;
  final int? lastCompletedMs;
  final int observedMs;
  final int queued;
  final int skipped;
  final int unreadShared;
  Map<String, dynamic> toJson() => {
    'completed': completed,
    'device_id': deviceId,
    'done': done,
    'failed': failed,
    if (lastCompletedMs != null) 'last_completed_ms': lastCompletedMs!,
    'observed_ms': observedMs,
    'queued': queued,
    'skipped': skipped,
    'unread_shared': unreadShared,
  };
}

class PhotosPhoneBackups {
  const PhotosPhoneBackups({required this.reports});

  factory PhotosPhoneBackups.fromJson(Map<String, dynamic> json) =>
      PhotosPhoneBackups(
        reports: (json['reports'] as List<dynamic>)
            .map(
              (item) =>
                  PhotosPhoneBackup.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<PhotosPhoneBackup> reports;
  Map<String, dynamic> toJson() => {
    'reports': reports.map((item) => item.toJson()).toList(),
  };
}

/// Photos to remove from an album, by global id.
class PhotosRemoveAssets {
  const PhotosRemoveAssets({this.assets});

  factory PhotosRemoveAssets.fromJson(Map<String, dynamic> json) =>
      PhotosRemoveAssets(
        assets: json['assets'] == null
            ? null
            : (json['assets'] as List<dynamic>)
                  .map((item) => item as String)
                  .toList(),
      );

  final List<String>? assets;
  Map<String, dynamic> toJson() => {
    if (assets != null) 'assets': assets!.map((item) => item).toList(),
  };
}

/// Why an id was not removed. One reason covers every case, so an answer never tells a photo
/// the caller cannot see from one the album does not hold.
enum PhotosRemoveSkipReason {
  notFound('not-found');

  const PhotosRemoveSkipReason(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static PhotosRemoveSkipReason fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () =>
        throw FormatException('Unknown PhotosRemoveSkipReason: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// An id a removal left alone.
class PhotosRemoveSkipped {
  const PhotosRemoveSkipped({required this.id, required this.reason});

  factory PhotosRemoveSkipped.fromJson(Map<String, dynamic> json) =>
      PhotosRemoveSkipped(
        id: json['id'] as String,
        reason: PhotosRemoveSkipReason.fromJson(json['reason'] as String),
      );

  final String id;
  final PhotosRemoveSkipReason reason;
  Map<String, dynamic> toJson() => {'id': id, 'reason': reason.toJson()};
}

/// What a removal did, in the order the request named the ids.
class PhotosRemovedAssets {
  const PhotosRemovedAssets({required this.removed, required this.skipped});

  factory PhotosRemovedAssets.fromJson(Map<String, dynamic> json) =>
      PhotosRemovedAssets(
        removed: (json['removed'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        skipped: (json['skipped'] as List<dynamic>)
            .map(
              (item) =>
                  PhotosRemoveSkipped.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<String> removed;
  final List<PhotosRemoveSkipped> skipped;
  Map<String, dynamic> toJson() => {
    'removed': removed.map((item) => item).toList(),
    'skipped': skipped.map((item) => item.toJson()).toList(),
  };
}

class PhotosReportPhoneBackup {
  const PhotosReportPhoneBackup({
    required this.household,
    required this.report,
  });

  factory PhotosReportPhoneBackup.fromJson(Map<String, dynamic> json) =>
      PhotosReportPhoneBackup(
        household: json['household'] as String,
        report: PhotosPhoneBackup.fromJson(
          json['report'] as Map<String, dynamic>,
        ),
      );

  final String household;
  final PhotosPhoneBackup report;
  Map<String, dynamic> toJson() => {
    'household': household,
    'report': report.toJson(),
  };
}

/// Finding photos by what they show.
class PhotosSemantic {
  const PhotosSemantic({required this.enabled, required this.reading});

  factory PhotosSemantic.fromJson(Map<String, dynamic> json) => PhotosSemantic(
    enabled: json['enabled'] as bool,
    reading: json['reading'] as bool,
  );

  final bool enabled;
  final bool reading;
  Map<String, dynamic> toJson() => {'enabled': enabled, 'reading': reading};
}

/// The flags to set on a list of assets, for the caller's account.
class PhotosSetStateRequest {
  const PhotosSetStateRequest({
    this.archived,
    required this.assets,
    this.favourite,
  });

  factory PhotosSetStateRequest.fromJson(Map<String, dynamic> json) =>
      PhotosSetStateRequest(
        archived: json['archived'] == null ? null : json['archived'] as bool,
        assets: (json['assets'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        favourite: json['favourite'] == null ? null : json['favourite'] as bool,
      );

  final bool? archived;
  final List<String> assets;
  final bool? favourite;
  Map<String, dynamic> toJson() => {
    if (archived != null) 'archived': archived!,
    'assets': assets.map((item) => item).toList(),
    if (favourite != null) 'favourite': favourite!,
  };
}

/// The answers, one per distinct id, in the order the ids first appeared.
class PhotosSetStateResult {
  const PhotosSetStateResult({required this.results});

  factory PhotosSetStateResult.fromJson(Map<String, dynamic> json) =>
      PhotosSetStateResult(
        results: (json['results'] as List<dynamic>)
            .map(
              (item) =>
                  PhotosStateResult.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<PhotosStateResult> results;
  Map<String, dynamic> toJson() => {
    'results': results.map((item) => item.toJson()).toList(),
  };
}

/// Why an id was not added.
enum PhotosSkipReason {
  notFound('not-found'),
  forbidden('forbidden'),
  alreadyPresent('already-present');

  const PhotosSkipReason(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static PhotosSkipReason fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown PhotosSkipReason: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// An id an add left out.
class PhotosSkippedAsset {
  const PhotosSkippedAsset({required this.id, required this.reason});

  factory PhotosSkippedAsset.fromJson(Map<String, dynamic> json) =>
      PhotosSkippedAsset(
        id: json['id'] as String,
        reason: PhotosSkipReason.fromJson(json['reason'] as String),
      );

  final String id;
  final PhotosSkipReason reason;
  Map<String, dynamic> toJson() => {'id': id, 'reason': reason.toJson()};
}

/// Which faces of a person are somebody else.
class PhotosSplitPerson {
  const PhotosSplitPerson({required this.faces, this.name});

  factory PhotosSplitPerson.fromJson(Map<String, dynamic> json) =>
      PhotosSplitPerson(
        faces: (json['faces'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        name: json['name'] == null ? null : json['name'] as String,
      );

  final List<String> faces;
  final String? name;
  Map<String, dynamic> toJson() => {
    'faces': faces.map((item) => item).toList(),
    if (name != null) 'name': name!,
  };
}

/// The answer for one asset.
class PhotosStateResult {
  const PhotosStateResult({required this.id, required this.status});

  factory PhotosStateResult.fromJson(Map<String, dynamic> json) =>
      PhotosStateResult(
        id: json['id'] as String,
        status: PhotosStateStatus.fromJson(json['status'] as String),
      );

  final String id;
  final PhotosStateStatus status;
  Map<String, dynamic> toJson() => {'id': id, 'status': status.toJson()};
}

/// What became of one id.
enum PhotosStateStatus {
  updated('updated'),
  notFound('not-found');

  const PhotosStateStatus(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static PhotosStateStatus fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown PhotosStateStatus: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// How the household's photos are being looked after.
class PhotosStatus {
  const PhotosStatus({this.intelligence, this.mounted});

  factory PhotosStatus.fromJson(Map<String, dynamic> json) => PhotosStatus(
    intelligence: json['intelligence'] == null
        ? null
        : PhotosIntelligence.fromJson(
            json['intelligence'] as Map<String, dynamic>,
          ),
    mounted: json['mounted'] == null
        ? null
        : MountedPhotos.fromJson(json['mounted'] as Map<String, dynamic>),
  );

  final PhotosIntelligence? intelligence;
  final MountedPhotos? mounted;
  Map<String, dynamic> toJson() => {
    if (intelligence != null) 'intelligence': intelligence!.toJson(),
    if (mounted != null) 'mounted': mounted!.toJson(),
  };
}

class PhotosSuggestAlbum {
  const PhotosSuggestAlbum({required this.album});

  factory PhotosSuggestAlbum.fromJson(Map<String, dynamic> json) =>
      PhotosSuggestAlbum(album: json['album'] as String);

  final String album;
  Map<String, dynamic> toJson() => {'album': album};
}

/// Which photos do not show a person.
class PhotosTakeOffPerson {
  const PhotosTakeOffPerson({required this.assets});

  factory PhotosTakeOffPerson.fromJson(Map<String, dynamic> json) =>
      PhotosTakeOffPerson(
        assets: (json['assets'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
      );

  final List<String> assets;
  Map<String, dynamic> toJson() => {
    'assets': assets.map((item) => item).toList(),
  };
}

/// The photos that showed the person until now.
class PhotosTakenOffPerson {
  const PhotosTakenOffPerson({required this.assets});

  factory PhotosTakenOffPerson.fromJson(Map<String, dynamic> json) =>
      PhotosTakenOffPerson(
        assets: (json['assets'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
      );

  final List<String> assets;
  Map<String, dynamic> toJson() => {
    'assets': assets.map((item) => item).toList(),
  };
}

class PhotosTimelineBucket {
  const PhotosTimelineBucket({
    required this.count,
    required this.etag,
    required this.key,
  });

  factory PhotosTimelineBucket.fromJson(Map<String, dynamic> json) =>
      PhotosTimelineBucket(
        count: json['count'] as int,
        etag: json['etag'] as String,
        key: json['key'] as String,
      );

  final int count;
  final String etag;
  final String key;
  Map<String, dynamic> toJson() => {'count': count, 'etag': etag, 'key': key};
}

class PhotosTimelineBucketContents {
  const PhotosTimelineBucketContents({required this.items});

  factory PhotosTimelineBucketContents.fromJson(Map<String, dynamic> json) =>
      PhotosTimelineBucketContents(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => PhotosTimelineBucketItem.fromJson(
                item as Map<String, dynamic>,
              ),
            )
            .toList(),
      );

  final List<PhotosTimelineBucketItem> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

class PhotosTimelineBucketItem {
  const PhotosTimelineBucketItem({
    this.addedBy,
    required this.archived,
    this.durationMs,
    required this.favourite,
    this.h,
    required this.hasMotion,
    required this.id,
    required this.kind,
    this.new_,
    this.noCaptureDate,
    required this.takenLocal,
    required this.thumbV,
    this.thumbhash,
    this.w,
  });

  factory PhotosTimelineBucketItem.fromJson(
    Map<String, dynamic> json,
  ) => PhotosTimelineBucketItem(
    addedBy: json['added_by'] == null ? null : json['added_by'] as String,
    archived: json['archived'] as bool,
    durationMs: json['duration_ms'] == null ? null : json['duration_ms'] as int,
    favourite: json['favourite'] as bool,
    h: json['h'] == null ? null : json['h'] as int,
    hasMotion: json['has_motion'] as bool,
    id: json['id'] as String,
    kind: json['kind'] as String,
    new_: json['new'] == null ? null : json['new'] as bool,
    noCaptureDate: json['no_capture_date'] == null
        ? null
        : json['no_capture_date'] as bool,
    takenLocal: json['taken_local'] as String,
    thumbV: json['thumb_v'] as String,
    thumbhash: json['thumbhash'] == null ? null : json['thumbhash'] as String,
    w: json['w'] == null ? null : json['w'] as int,
  );

  final String? addedBy;
  final bool archived;
  final int? durationMs;
  final bool favourite;
  final int? h;
  final bool hasMotion;
  final String id;
  final String kind;
  final bool? new_;
  final bool? noCaptureDate;
  final String takenLocal;
  final String thumbV;
  final String? thumbhash;
  final int? w;
  Map<String, dynamic> toJson() => {
    if (addedBy != null) 'added_by': addedBy!,
    'archived': archived,
    if (durationMs != null) 'duration_ms': durationMs!,
    'favourite': favourite,
    if (h != null) 'h': h!,
    'has_motion': hasMotion,
    'id': id,
    'kind': kind,
    if (new_ != null) 'new': new_!,
    if (noCaptureDate != null) 'no_capture_date': noCaptureDate!,
    'taken_local': takenLocal,
    'thumb_v': thumbV,
    if (thumbhash != null) 'thumbhash': thumbhash!,
    if (w != null) 'w': w!,
  };
}

class PhotosTimelineBucketList {
  const PhotosTimelineBucketList({required this.buckets});

  factory PhotosTimelineBucketList.fromJson(Map<String, dynamic> json) =>
      PhotosTimelineBucketList(
        buckets: (json['buckets'] as List<dynamic>)
            .map(
              (item) =>
                  PhotosTimelineBucket.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
      );

  final List<PhotosTimelineBucket> buckets;
  Map<String, dynamic> toJson() => {
    'buckets': buckets.map((item) => item.toJson()).toList(),
  };
}

/// What an owner changes about an album; a field left out stays as it is.
class PhotosUpdateAlbum {
  const PhotosUpdateAlbum({
    this.cover,
    this.description,
    this.sort,
    this.title,
  });

  factory PhotosUpdateAlbum.fromJson(Map<String, dynamic> json) =>
      PhotosUpdateAlbum(
        cover: json.containsKey('cover')
            ? (json['cover'] == null
                  ? const Patch.clear()
                  : Patch.set(json['cover'] as String))
            : null,
        description: json['description'] == null
            ? null
            : json['description'] as String,
        sort: json['sort'] == null ? null : json['sort'] as String,
        title: json['title'] == null ? null : json['title'] as String,
      );

  final Patch<String>? cover;
  final String? description;
  final String? sort;
  final String? title;
  Map<String, dynamic> toJson() => {
    if (cover != null)
      'cover': switch (cover!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (description != null) 'description': description!,
    if (sort != null) 'sort': sort!,
    if (title != null) 'title': title!,
  };
}

/// What to change about a person (RFC 7396); what is left out stays as it is.
class PhotosUpdatePerson {
  const PhotosUpdatePerson({this.hidden, this.name});

  factory PhotosUpdatePerson.fromJson(Map<String, dynamic> json) =>
      PhotosUpdatePerson(
        hidden: json['hidden'] == null ? null : json['hidden'] as bool,
        name: json.containsKey('name')
            ? (json['name'] == null
                  ? const Patch.clear()
                  : Patch.set(json['name'] as String))
            : null,
      );

  final bool? hidden;
  final Patch<String>? name;
  Map<String, dynamic> toJson() => {
    if (hidden != null) 'hidden': hidden!,
    if (name != null)
      'name': switch (name!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
  };
}

/// The photo worker.
class PhotosWorker {
  const PhotosWorker({required this.state});

  factory PhotosWorker.fromJson(Map<String, dynamic> json) =>
      PhotosWorker(state: PhotosWorkerState.fromJson(json['state'] as String));

  final PhotosWorkerState state;
  Map<String, dynamic> toJson() => {'state': state.toJson()};
}

/// How the photo worker is.
enum PhotosWorkerState {
  notConfigured('not-configured'),
  ready('ready'),
  degraded('degraded'),
  unreachable('unreachable');

  const PhotosWorkerState(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static PhotosWorkerState fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown PhotosWorkerState: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// The channels this server delivers on.
class PreferenceChannels {
  const PreferenceChannels({required this.inApp});

  factory PreferenceChannels.fromJson(Map<String, dynamic> json) =>
      PreferenceChannels(inApp: json['in_app'] as bool);

  final bool inApp;
  Map<String, dynamic> toJson() => {'in_app': inApp};
}

/// The caller's preferences as they apply.
class Preferences {
  const Preferences({required this.categories});

  factory Preferences.fromJson(Map<String, dynamic> json) => Preferences(
    categories: (json['categories'] as List<dynamic>)
        .map(
          (item) => CategoryPreference.fromJson(item as Map<String, dynamic>),
        )
        .toList(),
  );

  final List<CategoryPreference> categories;
  Map<String, dynamic> toJson() => {
    'categories': categories.map((item) => item.toJson()).toList(),
  };
}

class PreviousSave {
  const PreviousSave({
    required this.replacedAt,
    required this.size,
    required this.version,
  });

  factory PreviousSave.fromJson(Map<String, dynamic> json) => PreviousSave(
    replacedAt: json['replaced_at'] as String,
    size: json['size'] as int,
    version: json['version'] as int,
  );

  final String replacedAt;
  final int size;
  final int version;
  Map<String, dynamic> toJson() => {
    'replaced_at': replacedAt,
    'size': size,
    'version': version,
  };
}

/// An RFC 9457 problem document; extension members vary by type.
class Problem {
  const Problem({
    this.detail,
    required this.status,
    required this.title,
    required this.type_,
  });

  factory Problem.fromJson(Map<String, dynamic> json) => Problem(
    detail: json['detail'] == null ? null : json['detail'] as String,
    status: json['status'] as int,
    title: json['title'] as String,
    type_: json['type'] as String,
  );

  final String? detail;
  final int status;
  final String title;
  final String type_;
  Map<String, dynamic> toJson() => {
    if (detail != null) 'detail': detail!,
    'status': status,
    'title': title,
    'type': type_,
  };
}

/// The answer of a permanent delete that a job will finish.
class PurgeAccepted {
  const PurgeAccepted({required this.job});

  factory PurgeAccepted.fromJson(Map<String, dynamic> json) =>
      PurgeAccepted(job: json['job'] as String);

  final String job;
  Map<String, dynamic> toJson() => {'job': job};
}

/// The body of a quota `PUT`.
class QuotaLimit {
  const QuotaLimit({required this.limitBytes});

  factory QuotaLimit.fromJson(Map<String, dynamic> json) =>
      QuotaLimit(limitBytes: json['limit_bytes'] as int);

  final int limitBytes;
  Map<String, dynamic> toJson() => {'limit_bytes': limitBytes};
}

class RecentDeletion {
  const RecentDeletion({
    required this.count,
    required this.id,
    required this.names,
    required this.restorableUntil,
  });

  factory RecentDeletion.fromJson(Map<String, dynamic> json) => RecentDeletion(
    count: json['count'] as int,
    id: json['id'] as String,
    names: (json['names'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    restorableUntil: DateTime.parse(json['restorable_until'] as String),
  );

  final int count;
  final String id;
  final List<String> names;
  final DateTime restorableUntil;
  Map<String, dynamic> toJson() => {
    'count': count,
    'id': id,
    'names': names.map((item) => item).toList(),
    'restorable_until': restorableUntil.toUtc().toIso8601String(),
  };
}

class RecentDeletionPage {
  const RecentDeletionPage({required this.items, required this.nextCursor});

  factory RecentDeletionPage.fromJson(Map<String, dynamic> json) =>
      RecentDeletionPage(
        items: (json['items'] as List<dynamic>)
            .map(
              (item) => RecentDeletion.fromJson(item as Map<String, dynamic>),
            )
            .toList(),
        nextCursor: json['next_cursor'] == null
            ? null
            : json['next_cursor'] as String,
      );

  final List<RecentDeletion> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

class RecoveryAudit {
  const RecoveryAudit({required this.items, required this.nextCursor});

  factory RecoveryAudit.fromJson(Map<String, dynamic> json) => RecoveryAudit(
    items: (json['items'] as List<dynamic>)
        .map((item) => RecoveryEntry.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<RecoveryEntry> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

class RecoveryCodeStatus {
  const RecoveryCodeStatus({required this.unused});

  factory RecoveryCodeStatus.fromJson(Map<String, dynamic> json) =>
      RecoveryCodeStatus(unused: json['unused'] as bool);

  final bool unused;
  Map<String, dynamic> toJson() => {'unused': unused};
}

class RecoveryCodes {
  const RecoveryCodes({required this.codes});

  factory RecoveryCodes.fromJson(Map<String, dynamic> json) => RecoveryCodes(
    codes: (json['codes'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
  );

  final List<String> codes;
  Map<String, dynamic> toJson() => {
    'codes': codes.map((item) => item).toList(),
  };
}

class RecoveryEntry {
  const RecoveryEntry({
    this.account,
    required this.id,
    required this.issuedAt,
    this.issuedBy,
    this.usedAt,
  });

  factory RecoveryEntry.fromJson(Map<String, dynamic> json) => RecoveryEntry(
    account: json['account'] == null
        ? null
        : RecoveryNamed.fromJson(json['account'] as Map<String, dynamic>),
    id: json['id'] as String,
    issuedAt: json['issued_at'] as String,
    issuedBy: json['issued_by'] == null
        ? null
        : RecoveryNamed.fromJson(json['issued_by'] as Map<String, dynamic>),
    usedAt: json['used_at'] == null ? null : json['used_at'] as String,
  );

  final RecoveryNamed? account;
  final String id;
  final String issuedAt;
  final RecoveryNamed? issuedBy;
  final String? usedAt;
  Map<String, dynamic> toJson() => {
    if (account != null) 'account': account!.toJson(),
    'id': id,
    'issued_at': issuedAt,
    if (issuedBy != null) 'issued_by': issuedBy!.toJson(),
    if (usedAt != null) 'used_at': usedAt!,
  };
}

class RecoveryNamed {
  const RecoveryNamed({required this.displayName, required this.id});

  factory RecoveryNamed.fromJson(Map<String, dynamic> json) => RecoveryNamed(
    displayName: json['display_name'] as String,
    id: json['id'] as String,
  );

  final String displayName;
  final String id;
  Map<String, dynamic> toJson() => {'display_name': displayName, 'id': id};
}

/// The body of `POST /share-links/redeem`.
class RedeemRequest {
  const RedeemRequest({this.password, required this.token});

  factory RedeemRequest.fromJson(Map<String, dynamic> json) => RedeemRequest(
    password: json['password'] == null ? null : json['password'] as String,
    token: json['token'] as String,
  );

  final String? password;
  final String token;
  Map<String, dynamic> toJson() => {
    if (password != null) 'password': password!,
    'token': token,
  };
}

/// The access token a redeemed link returns.
class RedeemedToken {
  const RedeemedToken({
    required this.accessToken,
    required this.expiresAt,
    required this.expiresIn,
    required this.object,
    required this.role,
    this.submissionUrl,
    required this.tokenType,
  });

  factory RedeemedToken.fromJson(Map<String, dynamic> json) => RedeemedToken(
    accessToken: json['access_token'] as String,
    expiresAt: json['expires_at'] as String,
    expiresIn: json['expires_in'] as int,
    object: json['object'] as String,
    role: json['role'] as String,
    submissionUrl: json['submission_url'] == null
        ? null
        : json['submission_url'] as String,
    tokenType: json['token_type'] as String,
  );

  final String accessToken;
  final String expiresAt;
  final int expiresIn;
  final String object;
  final String role;
  final String? submissionUrl;
  final String tokenType;
  Map<String, dynamic> toJson() => {
    'access_token': accessToken,
    'expires_at': expiresAt,
    'expires_in': expiresIn,
    'object': object,
    'role': role,
    if (submissionUrl != null) 'submission_url': submissionUrl!,
    'token_type': tokenType,
  };
}

/// A durable reindex run's public status.
class ReindexRun {
  const ReindexRun({required this.id, required this.state});

  factory ReindexRun.fromJson(Map<String, dynamic> json) =>
      ReindexRun(id: json['id'] as String, state: json['state'] as String);

  final String id;
  final String state;
  Map<String, dynamic> toJson() => {'id': id, 'state': state};
}

/// The body of `PUT /api/v1/admin/files/mounts/{id}`.
class RenameFolder {
  const RenameFolder({required this.label});

  factory RenameFolder.fromJson(Map<String, dynamic> json) =>
      RenameFolder(label: json['label'] as String);

  final String label;
  Map<String, dynamic> toJson() => {'label': label};
}

/// The body of `POST /files/{id}/note-rename`.
class RenameNote {
  const RenameNote({this.changeLinks, this.dryRun, required this.name});

  factory RenameNote.fromJson(Map<String, dynamic> json) => RenameNote(
    changeLinks: json['change_links'] == null
        ? null
        : json['change_links'] as bool,
    dryRun: json['dry_run'] == null ? null : json['dry_run'] as bool,
    name: json['name'] as String,
  );

  final bool? changeLinks;
  final bool? dryRun;
  final String name;
  Map<String, dynamic> toJson() => {
    if (changeLinks != null) 'change_links': changeLinks!,
    if (dryRun != null) 'dry_run': dryRun!,
    'name': name,
  };
}

class RenameShoppingItem {
  const RenameShoppingItem({required this.label, required this.revision});

  factory RenameShoppingItem.fromJson(Map<String, dynamic> json) =>
      RenameShoppingItem(
        label: json['label'] as String,
        revision: json['revision'] as int,
      );

  final String label;
  final int revision;
  Map<String, dynamic> toJson() => {'label': label, 'revision': revision};
}

class RenameTaskList {
  const RenameTaskList({required this.name, required this.revision});

  factory RenameTaskList.fromJson(Map<String, dynamic> json) => RenameTaskList(
    name: json['name'] as String,
    revision: json['revision'] as int,
  );

  final String name;
  final int revision;
  Map<String, dynamic> toJson() => {'name': name, 'revision': revision};
}

/// What a rename did, or would do.
class RenamedNote {
  const RenamedNote({
    required this.changed,
    required this.id,
    required this.linksChecked,
    required this.name,
    required this.notChanged,
    required this.tooManyLinks,
  });

  factory RenamedNote.fromJson(Map<String, dynamic> json) => RenamedNote(
    changed: json['changed'] as int,
    id: json['id'] as String,
    linksChecked: json['links_checked'] as bool,
    name: json['name'] as String,
    notChanged: json['not_changed'] as int,
    tooManyLinks: json['too_many_links'] as bool,
  );

  final int changed;
  final String id;
  final bool linksChecked;
  final String name;
  final int notChanged;
  final bool tooManyLinks;
  Map<String, dynamic> toJson() => {
    'changed': changed,
    'id': id,
    'links_checked': linksChecked,
    'name': name,
    'not_changed': notChanged,
    'too_many_links': tooManyLinks,
  };
}

/// The answer of an accepted rescan.
class RescanAccepted {
  const RescanAccepted({required this.job});

  factory RescanAccepted.fromJson(Map<String, dynamic> json) =>
      RescanAccepted(job: json['job'] as String);

  final String job;
  Map<String, dynamic> toJson() => {'job': job};
}

class RescanJob {
  const RescanJob({required this.job});

  factory RescanJob.fromJson(Map<String, dynamic> json) =>
      RescanJob(job: json['job'] as String);

  final String job;
  Map<String, dynamic> toJson() => {'job': job};
}

/// `POST /mounts/{id}/scan`.
class RescanRequest {
  const RescanRequest({this.acceptNewRoot, this.confirmRemovals});

  factory RescanRequest.fromJson(Map<String, dynamic> json) => RescanRequest(
    acceptNewRoot: json['accept_new_root'] == null
        ? null
        : json['accept_new_root'] as bool,
    confirmRemovals: json['confirm_removals'] == null
        ? null
        : json['confirm_removals'] as int,
  );

  final bool? acceptNewRoot;
  final int? confirmRemovals;
  Map<String, dynamic> toJson() => {
    if (acceptNewRoot != null) 'accept_new_root': acceptNewRoot!,
    if (confirmRemovals != null) 'confirm_removals': confirmRemovals!,
  };
}

/// The body of `POST /objects/resolve`.
class ResolveRequest {
  const ResolveRequest({required this.ids});

  factory ResolveRequest.fromJson(Map<String, dynamic> json) => ResolveRequest(
    ids: (json['ids'] as List<dynamic>).map((item) => item as String).toList(),
  );

  final List<String> ids;
  Map<String, dynamic> toJson() => {'ids': ids.map((item) => item).toList()};
}

/// The answer of `POST /objects/resolve`.
class ResolveResult {
  const ResolveResult({required this.items, required this.notFound});

  factory ResolveResult.fromJson(Map<String, dynamic> json) => ResolveResult(
    items: (json['items'] as List<dynamic>)
        .map((item) => SummaryDto.fromJson(item as Map<String, dynamic>))
        .toList(),
    notFound: (json['not_found'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
  );

  final List<SummaryDto> items;
  final List<String> notFound;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'not_found': notFound.map((item) => item).toList(),
  };
}

class Restore {
  const Restore({required this.backupTakenAt, required this.id});

  factory Restore.fromJson(Map<String, dynamic> json) => Restore(
    backupTakenAt: json['backup_taken_at'] as String,
    id: json['id'] as String,
  );

  final String backupTakenAt;
  final String id;
  Map<String, dynamic> toJson() => {'backup_taken_at': backupTakenAt, 'id': id};
}

class RestoredTasks {
  const RestoredTasks({required this.restored});

  factory RestoredTasks.fromJson(Map<String, dynamic> json) =>
      RestoredTasks(restored: json['restored'] as int);

  final int restored;
  Map<String, dynamic> toJson() => {'restored': restored};
}

class RotatedSecret {
  const RotatedSecret({required this.clientId, required this.clientSecret});

  factory RotatedSecret.fromJson(Map<String, dynamic> json) => RotatedSecret(
    clientId: json['client_id'] as String,
    clientSecret: json['client_secret'] as String,
  );

  final String clientId;
  final String clientSecret;
  Map<String, dynamic> toJson() => {
    'client_id': clientId,
    'client_secret': clientSecret,
  };
}

/// A note that a move saved.
class SavedNote {
  const SavedNote({required this.id, required this.version});

  factory SavedNote.fromJson(Map<String, dynamic> json) =>
      SavedNote(id: json['id'] as String, version: json['version'] as int);

  final String id;
  final int version;
  Map<String, dynamic> toJson() => {'id': id, 'version': version};
}

class SavedVersion {
  const SavedVersion({
    required this.replacedAt,
    this.savedAt,
    this.savedBy,
    required this.size,
    required this.version,
  });

  factory SavedVersion.fromJson(Map<String, dynamic> json) => SavedVersion(
    replacedAt: json['replaced_at'] as String,
    savedAt: json['saved_at'] == null ? null : json['saved_at'] as String,
    savedBy: json['saved_by'] == null ? null : json['saved_by'] as String,
    size: json['size'] as int,
    version: json['version'] as int,
  );

  final String replacedAt;
  final String? savedAt;
  final String? savedBy;
  final int size;
  final int version;
  Map<String, dynamic> toJson() => {
    'replaced_at': replacedAt,
    if (savedAt != null) 'saved_at': savedAt!,
    if (savedBy != null) 'saved_by': savedBy!,
    'size': size,
    'version': version,
  };
}

/// Counts for a requested facet key.
class SearchFacet {
  const SearchFacet({required this.key, required this.values});

  factory SearchFacet.fromJson(Map<String, dynamic> json) => SearchFacet(
    key: json['key'] as String,
    values: (json['values'] as List<dynamic>)
        .map((item) => SearchFacetCount.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final String key;
  final List<SearchFacetCount> values;
  Map<String, dynamic> toJson() => {
    'key': key,
    'values': values.map((item) => item.toJson()).toList(),
  };
}

/// One requested facet and its visible counts.
class SearchFacetCount {
  const SearchFacetCount({required this.count, required this.value});

  factory SearchFacetCount.fromJson(Map<String, dynamic> json) =>
      SearchFacetCount(
        count: json['count'] as int,
        value: json['value'] as String,
      );

  final int count;
  final String value;
  Map<String, dynamic> toJson() => {'count': count, 'value': value};
}

/// A search item combines the current object summary with the indexed snippet and rank.
class SearchItem {
  const SearchItem({
    required this.deepLink,
    required this.icon,
    required this.id,
    this.inOwnSpace,
    this.line,
    this.mime,
    required this.score,
    this.sharedSpace,
    required this.snippet,
    this.subtitle,
    required this.title,
    required this.type_,
    required this.updatedAt,
    this.webUrl,
  });

  factory SearchItem.fromJson(Map<String, dynamic> json) => SearchItem(
    deepLink: json['deep_link'] as String,
    icon: json['icon'] as String,
    id: json['id'] as String,
    inOwnSpace: json['in_own_space'] == null
        ? null
        : json['in_own_space'] as bool,
    line: json['line'] == null
        ? null
        : SummaryLineDto.fromJson(json['line'] as Map<String, dynamic>),
    mime: json['mime'] == null ? null : json['mime'] as String,
    score: json['score'] as double,
    sharedSpace: json['shared_space'] == null
        ? null
        : SharedSpaceDto.fromJson(json['shared_space'] as Map<String, dynamic>),
    snippet: json['snippet'] as String,
    subtitle: json['subtitle'] == null ? null : json['subtitle'] as String,
    title: json['title'] as String,
    type_: json['type'] as String,
    updatedAt: json['updated_at'] as String,
    webUrl: json['web_url'] == null ? null : json['web_url'] as String,
  );

  final String deepLink;
  final String icon;
  final String id;
  final bool? inOwnSpace;
  final SummaryLineDto? line;
  final String? mime;
  final double score;
  final SharedSpaceDto? sharedSpace;
  final String snippet;
  final String? subtitle;
  final String title;
  final String type_;
  final String updatedAt;
  final String? webUrl;
  Map<String, dynamic> toJson() => {
    'deep_link': deepLink,
    'icon': icon,
    'id': id,
    if (inOwnSpace != null) 'in_own_space': inOwnSpace!,
    if (line != null) 'line': line!.toJson(),
    if (mime != null) 'mime': mime!,
    'score': score,
    if (sharedSpace != null) 'shared_space': sharedSpace!.toJson(),
    'snippet': snippet,
    if (subtitle != null) 'subtitle': subtitle!,
    'title': title,
    'type': type_,
    'updated_at': updatedAt,
    if (webUrl != null) 'web_url': webUrl!,
  };
}

/// Optional filter for a reindex run.
class SearchReindexRequest {
  const SearchReindexRequest({this.type_});

  factory SearchReindexRequest.fromJson(Map<String, dynamic> json) =>
      SearchReindexRequest(
        type_: json['type'] == null ? null : json['type'] as String,
      );

  final String? type_;
  Map<String, dynamic> toJson() => {if (type_ != null) 'type': type_!};
}

/// One visible search page.
class SearchResponse {
  const SearchResponse({
    required this.facets,
    required this.facetsExact,
    required this.items,
    this.nextCursor,
    this.semantic,
  });

  factory SearchResponse.fromJson(Map<String, dynamic> json) => SearchResponse(
    facets: (json['facets'] as List<dynamic>)
        .map((item) => SearchFacet.fromJson(item as Map<String, dynamic>))
        .toList(),
    facetsExact: json['facets_exact'] as bool,
    items: (json['items'] as List<dynamic>)
        .map((item) => SearchItem.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
    semantic: json['semantic'] == null ? null : json['semantic'] as bool,
  );

  final List<SearchFacet> facets;
  final bool facetsExact;
  final List<SearchItem> items;
  final String? nextCursor;
  final bool? semantic;
  Map<String, dynamic> toJson() => {
    'facets': facets.map((item) => item.toJson()).toList(),
    'facets_exact': facetsExact,
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
    if (semantic != null) 'semantic': semantic!,
  };
}

/// The body of search settings routes.
class SearchSettings {
  const SearchSettings({required this.language});

  factory SearchSettings.fromJson(Map<String, dynamic> json) =>
      SearchSettings(language: json['language'] as String);

  final String language;
  Map<String, dynamic> toJson() => {'language': language};
}

class ServiceAccountRequest {
  const ServiceAccountRequest({required this.role});

  factory ServiceAccountRequest.fromJson(Map<String, dynamic> json) =>
      ServiceAccountRequest(role: json['role'] as String);

  final String role;
  Map<String, dynamic> toJson() => {'role': role};
}

class SetShoppingChecked {
  const SetShoppingChecked({required this.checked, required this.revision});

  factory SetShoppingChecked.fromJson(Map<String, dynamic> json) =>
      SetShoppingChecked(
        checked: json['checked'] as bool,
        revision: json['revision'] as int,
      );

  final bool checked;
  final int revision;
  Map<String, dynamic> toJson() => {'checked': checked, 'revision': revision};
}

/// The settings document of one module, as `GET /settings/{module}` returns it.
class SettingsDocument {
  const SettingsDocument({required this.account, required this.household});

  factory SettingsDocument.fromJson(Map<String, dynamic> json) =>
      SettingsDocument(
        account: (json['account'] as Map<String, dynamic>).map(
          (key, item) => MapEntry(key, item as Object?),
        ),
        household: (json['household'] as Map<String, dynamic>).map(
          (key, item) => MapEntry(key, item as Object?),
        ),
      );

  final Map<String, Object?> account;
  final Map<String, Object?> household;
  Map<String, dynamic> toJson() => {
    'account': account.map((key, item) => MapEntry(key, item)),
    'household': household.map((key, item) => MapEntry(key, item)),
  };
}

/// One share.
class ShareItem {
  const ShareItem({
    this.audience,
    required this.createdAt,
    this.createdBy,
    this.etag,
    this.expiresAt,
    required this.id,
    required this.object,
    required this.role,
    required this.subject,
  });

  factory ShareItem.fromJson(Map<String, dynamic> json) => ShareItem(
    audience: json['audience'] == null
        ? null
        : Audience.fromJson(json['audience'] as String),
    createdAt: json['created_at'] as String,
    createdBy: json['created_by'] == null ? null : json['created_by'] as String,
    etag: json['etag'] == null ? null : json['etag'] as String,
    expiresAt: json['expires_at'] == null ? null : json['expires_at'] as String,
    id: json['id'] as String,
    object: ObjectDto.fromJson(json['object'] as Map<String, dynamic>),
    role: json['role'] as String,
    subject: json['subject'] as String,
  );

  final Audience? audience;
  final String createdAt;
  final String? createdBy;
  final String? etag;
  final String? expiresAt;
  final String id;
  final ObjectDto object;
  final String role;
  final String subject;
  Map<String, dynamic> toJson() => {
    if (audience != null) 'audience': audience!.toJson(),
    'created_at': createdAt,
    if (createdBy != null) 'created_by': createdBy!,
    if (etag != null) 'etag': etag!,
    if (expiresAt != null) 'expires_at': expiresAt!,
    'id': id,
    'object': object.toJson(),
    'role': role,
    'subject': subject,
  };
}

/// The body of `POST /shares`.
class ShareRequest {
  const ShareRequest({
    this.audience,
    this.expiresAt,
    required this.object,
    required this.role,
    required this.subject,
  });

  factory ShareRequest.fromJson(Map<String, dynamic> json) => ShareRequest(
    audience: json['audience'] == null
        ? null
        : Audience.fromJson(json['audience'] as String),
    expiresAt: json['expires_at'] == null ? null : json['expires_at'] as String,
    object: json['object'] as String,
    role: json['role'] as String,
    subject: json['subject'] as String,
  );

  final Audience? audience;
  final String? expiresAt;
  final String object;
  final String role;
  final String subject;
  Map<String, dynamic> toJson() => {
    if (audience != null) 'audience': audience!.toJson(),
    if (expiresAt != null) 'expires_at': expiresAt!,
    'object': object,
    'role': role,
    'subject': subject,
  };
}

/// The body of `PATCH /shares/{id}`. What is left out stays as it is.
class ShareUpdate {
  const ShareUpdate({this.audience, this.expiresAt, this.role});

  factory ShareUpdate.fromJson(Map<String, dynamic> json) => ShareUpdate(
    audience: json.containsKey('audience')
        ? (json['audience'] == null
              ? const Patch.clear()
              : Patch.set(Audience.fromJson(json['audience'] as String)))
        : null,
    expiresAt: json.containsKey('expires_at')
        ? (json['expires_at'] == null
              ? const Patch.clear()
              : Patch.set(json['expires_at'] as String))
        : null,
    role: json.containsKey('role')
        ? (json['role'] == null
              ? const Patch.clear()
              : Patch.set(json['role'] as String))
        : null,
  );

  final Patch<Audience>? audience;
  final Patch<String>? expiresAt;
  final Patch<String>? role;
  Map<String, dynamic> toJson() => {
    if (audience != null)
      'audience': switch (audience!) {
        PatchSet<Audience>(:final value) => value.toJson(),
        PatchClear<Audience>() => null,
      },
    if (expiresAt != null)
      'expires_at': switch (expiresAt!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
    if (role != null)
      'role': switch (role!) {
        PatchSet<String>(:final value) => value,
        PatchClear<String>() => null,
      },
  };
}

/// The own space of somebody else, for a client that names it in the reader's language.
class SharedSpaceDto {
  const SharedSpaceDto({required this.folders, this.itself, this.ownerName});

  factory SharedSpaceDto.fromJson(Map<String, dynamic> json) => SharedSpaceDto(
    folders: (json['folders'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    itself: json['itself'] == null ? null : json['itself'] as bool,
    ownerName: json['owner_name'] == null ? null : json['owner_name'] as String,
  );

  final List<String> folders;
  final bool? itself;
  final String? ownerName;
  Map<String, dynamic> toJson() => {
    'folders': folders.map((item) => item).toList(),
    if (itself != null) 'itself': itself!,
    if (ownerName != null) 'owner_name': ownerName!,
  };
}

/// One page of shares.
class SharesPage {
  const SharesPage({required this.items, this.nextCursor});

  factory SharesPage.fromJson(Map<String, dynamic> json) => SharesPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => ShareItem.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<ShareItem> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// What the web shell boots from.
class ShellManifest {
  const ShellManifest({
    required this.build,
    required this.contract,
    required this.features,
    required this.household,
    this.importMap,
    required this.modules,
    required this.runtime,
    required this.systemApps,
    this.etag,
  });

  factory ShellManifest.fromJson(Map<String, dynamic> json) => ShellManifest(
    build: json['build'] as String,
    contract: json['contract'] as String,
    features: UiFeatures.fromJson(json['features'] as Map<String, dynamic>),
    household: UiHousehold.fromJson(json['household'] as Map<String, dynamic>),
    importMap: json['import_map'] == null
        ? null
        : UiImportMap.fromJson(json['import_map'] as Map<String, dynamic>),
    modules: (json['modules'] as List<dynamic>)
        .map((item) => UiModule.fromJson(item as Map<String, dynamic>))
        .toList(),
    runtime: UiRuntime.fromJson(json['runtime'] as Map<String, dynamic>),
    systemApps: (json['system_apps'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final String build;
  final String contract;
  final UiFeatures features;
  final UiHousehold household;
  final UiImportMap? importMap;
  final List<UiModule> modules;
  final UiRuntime runtime;
  final List<String> systemApps;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'build': build,
    'contract': contract,
    'features': features.toJson(),
    'household': household.toJson(),
    if (importMap != null) 'import_map': importMap!.toJson(),
    'modules': modules.map((item) => item.toJson()).toList(),
    'runtime': runtime.toJson(),
    'system_apps': systemApps.map((item) => item).toList(),
  };
}

class ShoppingItem {
  const ShoppingItem({
    required this.checked,
    this.hasPhoneNotes,
    required this.id,
    required this.label,
    this.repeatsOnPhone,
    required this.revision,
  });

  factory ShoppingItem.fromJson(Map<String, dynamic> json) => ShoppingItem(
    checked: json['checked'] as bool,
    hasPhoneNotes: json['has_phone_notes'] == null
        ? null
        : json['has_phone_notes'] as bool,
    id: json['id'] as String,
    label: json['label'] as String,
    repeatsOnPhone: json['repeats_on_phone'] == null
        ? null
        : json['repeats_on_phone'] as bool,
    revision: json['revision'] as int,
  );

  final bool checked;
  final bool? hasPhoneNotes;
  final String id;
  final String label;
  final bool? repeatsOnPhone;
  final int revision;
  Map<String, dynamic> toJson() => {
    'checked': checked,
    if (hasPhoneNotes != null) 'has_phone_notes': hasPhoneNotes!,
    'id': id,
    'label': label,
    if (repeatsOnPhone != null) 'repeats_on_phone': repeatsOnPhone!,
    'revision': revision,
  };
}

class ShoppingPage {
  const ShoppingPage({required this.items, required this.nextCursor});

  factory ShoppingPage.fromJson(Map<String, dynamic> json) => ShoppingPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => ShoppingItem.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<ShoppingItem> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

class SignOutRequest {
  const SignOutRequest({this.keepCurrent, this.revokeAppCredentials});

  factory SignOutRequest.fromJson(Map<String, dynamic> json) => SignOutRequest(
    keepCurrent: json['keep_current'] == null
        ? null
        : json['keep_current'] as bool,
    revokeAppCredentials: json['revoke_app_credentials'] == null
        ? null
        : json['revoke_app_credentials'] as bool,
  );

  final bool? keepCurrent;
  final bool? revokeAppCredentials;
  Map<String, dynamic> toJson() => {
    if (keepCurrent != null) 'keep_current': keepCurrent!,
    if (revokeAppCredentials != null)
      'revoke_app_credentials': revokeAppCredentials!,
  };
}

/// One usage level: bytes held and bytes reserved for open uploads.
class StorageLevel {
  const StorageLevel({
    this.limitBytes,
    required this.reservedBytes,
    required this.usedBytes,
  });

  factory StorageLevel.fromJson(Map<String, dynamic> json) => StorageLevel(
    limitBytes: json['limit_bytes'] == null ? null : json['limit_bytes'] as int,
    reservedBytes: json['reserved_bytes'] as int,
    usedBytes: json['used_bytes'] as int,
  );

  final int? limitBytes;
  final int reservedBytes;
  final int usedBytes;
  Map<String, dynamic> toJson() => {
    if (limitBytes != null) 'limit_bytes': limitBytes!,
    'reserved_bytes': reservedBytes,
    'used_bytes': usedBytes,
  };
}

/// The body of `GET /storage/usage`.
class StorageUsage {
  const StorageUsage({required this.account, this.household});

  factory StorageUsage.fromJson(Map<String, dynamic> json) => StorageUsage(
    account: StorageLevel.fromJson(json['account'] as Map<String, dynamic>),
    household: json['household'] == null
        ? null
        : StorageLevel.fromJson(json['household'] as Map<String, dynamic>),
  );

  final StorageLevel account;
  final StorageLevel? household;
  Map<String, dynamic> toJson() => {
    'account': account.toJson(),
    if (household != null) 'household': household!.toJson(),
  };
}

/// A calendar to subscribe to. Only its owner sees it.
class SubscriptionDraft {
  const SubscriptionDraft({
    required this.address,
    this.colour,
    required this.name,
  });

  factory SubscriptionDraft.fromJson(Map<String, dynamic> json) =>
      SubscriptionDraft(
        address: json['address'] as String,
        colour: json['colour'] == null ? null : json['colour'] as String,
        name: json['name'] as String,
      );

  final String address;
  final String? colour;
  final String name;
  Map<String, dynamic> toJson() => {
    'address': address,
    if (colour != null) 'colour': colour!,
    'name': name,
  };
}

/// What the calendar lists say about a subscription.
class SubscriptionInfo {
  const SubscriptionInfo({
    this.answeredBy,
    this.private,
    this.problem,
    required this.refreshedAt,
    this.server,
    this.skipped,
    required this.state,
  });

  factory SubscriptionInfo.fromJson(Map<String, dynamic> json) =>
      SubscriptionInfo(
        answeredBy: json['answered_by'] == null
            ? null
            : json['answered_by'] as String,
        private: json['private'] == null ? null : json['private'] as int,
        problem: json['problem'] == null
            ? null
            : SubscriptionProblem.fromJson(json['problem'] as String),
        refreshedAt: json['refreshed_at'] == null
            ? null
            : json['refreshed_at'] as String,
        server: json['server'] == null ? null : json['server'] as String,
        skipped: json['skipped'] == null ? null : json['skipped'] as int,
        state: SubscriptionState.fromJson(json['state'] as String),
      );

  final String? answeredBy;
  final int? private;
  final SubscriptionProblem? problem;
  final String? refreshedAt;
  final String? server;
  final int? skipped;
  final SubscriptionState state;
  Map<String, dynamic> toJson() => {
    if (answeredBy != null) 'answered_by': answeredBy!,
    if (private != null) 'private': private!,
    if (problem != null) 'problem': problem!.toJson(),
    'refreshed_at': refreshedAt,
    if (server != null) 'server': server!,
    if (skipped != null) 'skipped': skipped!,
    'state': state.toJson(),
  };
}

/// Why the last read failed, for the owner only.
enum SubscriptionProblem {
  address('address'),
  unreachable('unreachable'),
  answer('answer'),
  notCalendar('not_calendar'),
  tooLarge('too_large'),
  noUid('no_uid'),
  private('private'),
  empty('empty'),
  damaged('damaged'),
  delayed('delayed'),
  sealed_('sealed');

  const SubscriptionProblem(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static SubscriptionProblem fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown SubscriptionProblem: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// How a subscription is doing.
enum SubscriptionState {
  waiting('waiting'),
  current('current'),
  failing('failing'),
  stopped('stopped');

  const SubscriptionState(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static SubscriptionState fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown SubscriptionState: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// One resolved object.
class SummaryDto {
  const SummaryDto({
    required this.deepLink,
    required this.icon,
    required this.id,
    this.inOwnSpace,
    this.line,
    this.mime,
    this.sharedSpace,
    this.subtitle,
    required this.title,
    required this.type_,
    required this.updatedAt,
    this.webUrl,
  });

  factory SummaryDto.fromJson(Map<String, dynamic> json) => SummaryDto(
    deepLink: json['deep_link'] as String,
    icon: json['icon'] as String,
    id: json['id'] as String,
    inOwnSpace: json['in_own_space'] == null
        ? null
        : json['in_own_space'] as bool,
    line: json['line'] == null
        ? null
        : SummaryLineDto.fromJson(json['line'] as Map<String, dynamic>),
    mime: json['mime'] == null ? null : json['mime'] as String,
    sharedSpace: json['shared_space'] == null
        ? null
        : SharedSpaceDto.fromJson(json['shared_space'] as Map<String, dynamic>),
    subtitle: json['subtitle'] == null ? null : json['subtitle'] as String,
    title: json['title'] as String,
    type_: json['type'] as String,
    updatedAt: json['updated_at'] as String,
    webUrl: json['web_url'] == null ? null : json['web_url'] as String,
  );

  final String deepLink;
  final String icon;
  final String id;
  final bool? inOwnSpace;
  final SummaryLineDto? line;
  final String? mime;
  final SharedSpaceDto? sharedSpace;
  final String? subtitle;
  final String title;
  final String type_;
  final String updatedAt;
  final String? webUrl;
  Map<String, dynamic> toJson() => {
    'deep_link': deepLink,
    'icon': icon,
    'id': id,
    if (inOwnSpace != null) 'in_own_space': inOwnSpace!,
    if (line != null) 'line': line!.toJson(),
    if (mime != null) 'mime': mime!,
    if (sharedSpace != null) 'shared_space': sharedSpace!.toJson(),
    if (subtitle != null) 'subtitle': subtitle!,
    'title': title,
    'type': type_,
    'updated_at': updatedAt,
    if (webUrl != null) 'web_url': webUrl!,
  };
}

/// What an English subtitle is made of. Each part is left out when the subtitle does not
/// show it.
class SummaryLineDto {
  const SummaryLineDto({
    this.about,
    this.day,
    this.place,
    this.placeName,
    this.time,
    this.untitled,
    this.zone,
  });

  factory SummaryLineDto.fromJson(Map<String, dynamic> json) => SummaryLineDto(
    about: json['about'] == null ? null : json['about'] as String,
    day: json['day'] == null ? null : json['day'] as String,
    place: json['place'] == null ? null : json['place'] as String,
    placeName: json['place_name'] == null ? null : json['place_name'] as String,
    time: json['time'] == null ? null : json['time'] as String,
    untitled: json['untitled'] == null ? null : json['untitled'] as bool,
    zone: json['zone'] == null ? null : json['zone'] as String,
  );

  final String? about;
  final String? day;
  final String? place;
  final String? placeName;
  final String? time;
  final bool? untitled;
  final String? zone;
  Map<String, dynamic> toJson() => {
    if (about != null) 'about': about!,
    if (day != null) 'day': day!,
    if (place != null) 'place': place!,
    if (placeName != null) 'place_name': placeName!,
    if (time != null) 'time': time!,
    if (untitled != null) 'untitled': untitled!,
    if (zone != null) 'zone': zone!,
  };
}

class SyncPairing {
  const SyncPairing({
    required this.label,
    required this.pairingId,
    required this.receivedAt,
    required this.stale,
    required this.state,
  });

  factory SyncPairing.fromJson(Map<String, dynamic> json) => SyncPairing(
    label: json['label'] as String,
    pairingId: json['pairing_id'] as String,
    receivedAt: json['received_at'] as String,
    stale: json['stale'] as bool,
    state: json['state'] as String,
  );

  final String label;
  final String pairingId;
  final String receivedAt;
  final bool stale;
  final String state;
  Map<String, dynamic> toJson() => {
    'label': label,
    'pairing_id': pairingId,
    'received_at': receivedAt,
    'stale': stale,
    'state': state,
  };
}

sealed class SyncPairingContact {
  const SyncPairingContact();

  factory SyncPairingContact.fromJson(Object? json) {
    if (json is! Map<String, dynamic>) {
      throw FormatException('Expected an object of SyncPairingContact');
    }
    final tag = json['kind'];
    return switch (tag) {
      'register' => SyncPairingContactRegister.fromJson(json),
      'check' => SyncPairingContactCheck.fromJson(json),
      'stopped' => SyncPairingContactStopped.fromJson(json),
      _ => throw FormatException('Unknown SyncPairingContact kind $tag'),
    };
  }

  /// The discriminant of this variant.
  String get kind;

  Map<String, dynamic> toJson();
}

final class SyncPairingContactRegister extends SyncPairingContact {
  const SyncPairingContactRegister({required this.label});

  factory SyncPairingContactRegister.fromJson(Map<String, dynamic> json) =>
      SyncPairingContactRegister(label: json['label'] as String);

  final String label;

  @override
  String get kind => 'register';

  @override
  Map<String, dynamic> toJson() => {'kind': 'register', 'label': label};
}

final class SyncPairingContactCheck extends SyncPairingContact {
  const SyncPairingContactCheck();

  factory SyncPairingContactCheck.fromJson(Map<String, dynamic> json) =>
      const SyncPairingContactCheck();

  @override
  String get kind => 'check';

  @override
  Map<String, dynamic> toJson() => {'kind': 'check'};
}

final class SyncPairingContactStopped extends SyncPairingContact {
  const SyncPairingContactStopped();

  factory SyncPairingContactStopped.fromJson(Map<String, dynamic> json) =>
      const SyncPairingContactStopped();

  @override
  String get kind => 'stopped';

  @override
  Map<String, dynamic> toJson() => {'kind': 'stopped'};
}

class SyncPairingStop {
  const SyncPairingStop({required this.state});

  factory SyncPairingStop.fromJson(Map<String, dynamic> json) =>
      SyncPairingStop(state: json['state'] as String);

  final String state;
  Map<String, dynamic> toJson() => {'state': state};
}

class SyncPairings {
  const SyncPairings({required this.items});

  factory SyncPairings.fromJson(Map<String, dynamic> json) => SyncPairings(
    items: (json['items'] as List<dynamic>)
        .map((item) => SyncPairing.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<SyncPairing> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// One synchronized lyric line.
class SyncedLyric {
  const SyncedLyric({required this.startMs, required this.text});

  factory SyncedLyric.fromJson(Map<String, dynamic> json) => SyncedLyric(
    startMs: json['start_ms'] as int,
    text: json['text'] as String,
  );

  final int startMs;
  final String text;
  Map<String, dynamic> toJson() => {'start_ms': startMs, 'text': text};
}

sealed class TableCell {
  const TableCell();

  factory TableCell.fromJson(Object? json) {
    if (json is! Map<String, dynamic>) {
      throw FormatException('Expected an object of TableCell');
    }
    final tag = json['kind'];
    return switch (tag) {
      'text' => TableCellText.fromJson(json),
      'decimal' => TableCellDecimal.fromJson(json),
      'date' => TableCellDate.fromJson(json),
      'boolean' => TableCellBoolean.fromJson(json),
      _ => throw FormatException('Unknown TableCell kind $tag'),
    };
  }

  /// The discriminant of this variant.
  String get kind;

  Map<String, dynamic> toJson();
}

final class TableCellText extends TableCell {
  const TableCellText({required this.value});

  factory TableCellText.fromJson(Map<String, dynamic> json) =>
      TableCellText(value: json['value'] as String);

  final String value;

  @override
  String get kind => 'text';

  @override
  Map<String, dynamic> toJson() => {'kind': 'text', 'value': value};
}

final class TableCellDecimal extends TableCell {
  const TableCellDecimal({required this.value});

  factory TableCellDecimal.fromJson(Map<String, dynamic> json) =>
      TableCellDecimal(value: json['value'] as String);

  final String value;

  @override
  String get kind => 'decimal';

  @override
  Map<String, dynamic> toJson() => {'kind': 'decimal', 'value': value};
}

final class TableCellDate extends TableCell {
  const TableCellDate({required this.value});

  factory TableCellDate.fromJson(Map<String, dynamic> json) =>
      TableCellDate(value: json['value'] as String);

  final String value;

  @override
  String get kind => 'date';

  @override
  Map<String, dynamic> toJson() => {'kind': 'date', 'value': value};
}

final class TableCellBoolean extends TableCell {
  const TableCellBoolean({required this.value});

  factory TableCellBoolean.fromJson(Map<String, dynamic> json) =>
      TableCellBoolean(value: json['value'] as bool);

  final bool value;

  @override
  String get kind => 'boolean';

  @override
  Map<String, dynamic> toJson() => {'kind': 'boolean', 'value': value};
}

class TableField {
  const TableField({required this.id, required this.kind, required this.name});

  factory TableField.fromJson(Map<String, dynamic> json) => TableField(
    id: json['id'] as String,
    kind: TableFieldKind.fromJson(json['kind'] as String),
    name: json['name'] as String,
  );

  final String id;
  final TableFieldKind kind;
  final String name;
  Map<String, dynamic> toJson() => {
    'id': id,
    'kind': kind.toJson(),
    'name': name,
  };
}

enum TableFieldKind {
  text('text'),
  decimal('decimal'),
  boolean('boolean'),
  date('date');

  const TableFieldKind(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static TableFieldKind fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown TableFieldKind: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

class TableFieldName {
  const TableFieldName({required this.name});

  factory TableFieldName.fromJson(Map<String, dynamic> json) =>
      TableFieldName(name: json['name'] as String);

  final String name;
  Map<String, dynamic> toJson() => {'name': name};
}

class TableGrant {
  const TableGrant({required this.role});

  factory TableGrant.fromJson(Map<String, dynamic> json) =>
      TableGrant(role: TableGrantRole.fromJson(json['role'] as String));

  final TableGrantRole role;
  Map<String, dynamic> toJson() => {'role': role.toJson()};
}

enum TableGrantRole {
  reader('reader'),
  editor('editor');

  const TableGrantRole(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static TableGrantRole fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown TableGrantRole: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

class TableMember {
  const TableMember({required this.accountId, required this.role});

  factory TableMember.fromJson(Map<String, dynamic> json) => TableMember(
    accountId: json['account_id'] as String,
    role: TableGrantRole.fromJson(json['role'] as String),
  );

  final String accountId;
  final TableGrantRole role;
  Map<String, dynamic> toJson() => {
    'account_id': accountId,
    'role': role.toJson(),
  };
}

class TableMemberPage {
  const TableMemberPage({required this.items});

  factory TableMemberPage.fromJson(Map<String, dynamic> json) =>
      TableMemberPage(
        items: (json['items'] as List<dynamic>)
            .map((item) => TableMember.fromJson(item as Map<String, dynamic>))
            .toList(),
      );

  final List<TableMember> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

class TablePatch {
  const TablePatch({required this.cells});

  factory TablePatch.fromJson(Map<String, dynamic> json) => TablePatch(
    cells: (json['cells'] as Map<String, dynamic>).map(
      (key, item) => MapEntry(
        key,
        item == null ? null : TableCell.fromJson(item as Map<String, dynamic>),
      ),
    ),
  );

  final Map<String, TableCell?> cells;
  Map<String, dynamic> toJson() => {
    'cells': cells.map((key, item) => MapEntry(key, item?.toJson())),
  };
}

class TableResourceLink {
  const TableResourceLink({required this.uri});

  factory TableResourceLink.fromJson(Map<String, dynamic> json) =>
      TableResourceLink(uri: json['uri'] as String);

  final String uri;
  Map<String, dynamic> toJson() => {'uri': uri};
}

enum TableRole {
  owner('owner'),
  editor('editor'),
  reader('reader');

  const TableRole(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static TableRole fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown TableRole: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

class TableRow {
  const TableRow({
    required this.cells,
    required this.id,
    required this.revision,
    this.etag,
  });

  factory TableRow.fromJson(Map<String, dynamic> json) => TableRow(
    cells: (json['cells'] as Map<String, dynamic>).map(
      (key, item) =>
          MapEntry(key, TableCell.fromJson(item as Map<String, dynamic>)),
    ),
    id: json['id'] as String,
    revision: json['revision'] as int,
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final Map<String, TableCell> cells;
  final String id;
  final int revision;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'cells': cells.map((key, item) => MapEntry(key, item.toJson())),
    'id': id,
    'revision': revision,
  };
}

class TableRowPage {
  const TableRowPage({required this.items, required this.nextCursor});

  factory TableRowPage.fromJson(Map<String, dynamic> json) => TableRowPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => TableRow.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<TableRow> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

class TableTitle {
  const TableTitle({required this.title});

  factory TableTitle.fromJson(Map<String, dynamic> json) =>
      TableTitle(title: json['title'] as String);

  final String title;
  Map<String, dynamic> toJson() => {'title': title};
}

/// A tag as the caller sees it.
class Tag {
  const Tag({
    required this.canChange,
    required this.colour,
    required this.household,
    required this.id,
    required this.name,
  });

  factory Tag.fromJson(Map<String, dynamic> json) => Tag(
    canChange: json['can_change'] as bool,
    colour: json['colour'] == null
        ? null
        : TagColour.fromJson(json['colour'] as String),
    household: json['household'] as bool,
    id: json['id'] as String,
    name: json['name'] as String,
  );

  final bool canChange;
  final TagColour? colour;
  final bool household;
  final String id;
  final String name;
  Map<String, dynamic> toJson() => {
    'can_change': canChange,
    'colour': colour?.toJson(),
    'household': household,
    'id': id,
    'name': name,
  };
}

/// Tags to put on objects and to take off them.
class TagAssignmentChange {
  const TagAssignmentChange({this.add, required this.objects, this.remove});

  factory TagAssignmentChange.fromJson(Map<String, dynamic> json) =>
      TagAssignmentChange(
        add: json['add'] == null
            ? null
            : (json['add'] as List<dynamic>)
                  .map((item) => item as String)
                  .toList(),
        objects: (json['objects'] as List<dynamic>)
            .map((item) => item as String)
            .toList(),
        remove: json['remove'] == null
            ? null
            : (json['remove'] as List<dynamic>)
                  .map((item) => item as String)
                  .toList(),
      );

  final List<String>? add;
  final List<String> objects;
  final List<String>? remove;
  Map<String, dynamic> toJson() => {
    if (add != null) 'add': add!.map((item) => item).toList(),
    'objects': objects.map((item) => item).toList(),
    if (remove != null) 'remove': remove!.map((item) => item).toList(),
  };
}

/// The tags on some objects.
class TagAssignments {
  const TagAssignments({required this.items, required this.notFound});

  factory TagAssignments.fromJson(Map<String, dynamic> json) => TagAssignments(
    items: (json['items'] as List<dynamic>)
        .map((item) => TaggedObject.fromJson(item as Map<String, dynamic>))
        .toList(),
    notFound: (json['not_found'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
  );

  final List<TaggedObject> items;
  final List<String> notFound;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'not_found': notFound.map((item) => item).toList(),
  };
}

/// What changes about a tag. What is left out stays as it is.
class TagChange {
  const TagChange({this.colour, this.name});

  factory TagChange.fromJson(Map<String, dynamic> json) => TagChange(
    colour: json.containsKey('colour')
        ? (json['colour'] == null
              ? const Patch.clear()
              : Patch.set(TagColour.fromJson(json['colour'] as String)))
        : null,
    name: json['name'] == null ? null : json['name'] as String,
  );

  final Patch<TagColour>? colour;
  final String? name;
  Map<String, dynamic> toJson() => {
    if (colour != null)
      'colour': switch (colour!) {
        PatchSet<TagColour>(:final value) => value.toJson(),
        PatchClear<TagColour>() => null,
      },
    if (name != null) 'name': name!,
  };
}

/// The colour of a tag, by name.
enum TagColour {
  red('red'),
  orange('orange'),
  green('green'),
  teal('teal'),
  blue('blue'),
  purple('purple'),
  grey('grey');

  const TagColour(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static TagColour fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown TagColour: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// The caller's private tags and those of the household, by name.
class TagList {
  const TagList({required this.items});

  factory TagList.fromJson(Map<String, dynamic> json) => TagList(
    items: (json['items'] as List<dynamic>)
        .map((item) => Tag.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final List<Tag> items;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
  };
}

/// Something that has a tag.
class TaggedItem {
  const TaggedItem({required this.object});

  factory TaggedItem.fromJson(Map<String, dynamic> json) => TaggedItem(
    object: SummaryDto.fromJson(json['object'] as Map<String, dynamic>),
  );

  final SummaryDto object;
  Map<String, dynamic> toJson() => {'object': object.toJson()};
}

/// One page of what has a tag.
class TaggedList {
  const TaggedList({required this.items, this.nextCursor});

  factory TaggedList.fromJson(Map<String, dynamic> json) => TaggedList(
    items: (json['items'] as List<dynamic>)
        .map((item) => TaggedItem.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<TaggedItem> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// An object and the tags on it that the caller sees.
class TaggedObject {
  const TaggedObject({required this.object, required this.tags});

  factory TaggedObject.fromJson(Map<String, dynamic> json) => TaggedObject(
    object: json['object'] as String,
    tags: (json['tags'] as List<dynamic>)
        .map((item) => Tag.fromJson(item as Map<String, dynamic>))
        .toList(),
  );

  final String object;
  final List<Tag> tags;
  Map<String, dynamic> toJson() => {
    'object': object,
    'tags': tags.map((item) => item.toJson()).toList(),
  };
}

class TaskDeletion {
  const TaskDeletion({required this.count, required this.deletionId});

  factory TaskDeletion.fromJson(Map<String, dynamic> json) => TaskDeletion(
    count: json['count'] as int,
    deletionId: json['deletion_id'] as String,
  );

  final int count;
  final String deletionId;
  Map<String, dynamic> toJson() => {'count': count, 'deletion_id': deletionId};
}

class TaskList {
  const TaskList({
    this.canChange,
    this.canTakeOver,
    this.deletable,
    required this.id,
    this.kind,
    required this.legacy,
    required this.name,
    this.owner,
    this.people,
    this.restorableUntil,
    required this.revision,
    this.seenBy,
    this.tasks,
  });

  factory TaskList.fromJson(Map<String, dynamic> json) => TaskList(
    canChange: json['can_change'] == null ? null : json['can_change'] as bool,
    canTakeOver: json['can_take_over'] == null
        ? null
        : json['can_take_over'] as bool,
    deletable: json['deletable'] == null ? null : json['deletable'] as bool,
    id: json['id'] as String,
    kind: json['kind'] == null ? null : json['kind'] as String,
    legacy: json['legacy'] == null ? null : json['legacy'] as String,
    name: json['name'] as String,
    owner: json['owner'] == null ? null : json['owner'] as String,
    people: json['people'] == null
        ? null
        : (json['people'] as List<dynamic>)
              .map((item) => item as String)
              .toList(),
    restorableUntil: json['restorable_until'] == null
        ? null
        : DateTime.parse(json['restorable_until'] as String),
    revision: json['revision'] as int,
    seenBy: json['seen_by'] == null ? null : json['seen_by'] as String,
    tasks: json['tasks'] == null ? null : json['tasks'] as int,
  );

  final bool? canChange;
  final bool? canTakeOver;
  final bool? deletable;
  final String id;
  final String? kind;
  final String? legacy;
  final String name;
  final String? owner;
  final List<String>? people;
  final DateTime? restorableUntil;
  final int revision;
  final String? seenBy;
  final int? tasks;
  Map<String, dynamic> toJson() => {
    if (canChange != null) 'can_change': canChange!,
    if (canTakeOver != null) 'can_take_over': canTakeOver!,
    if (deletable != null) 'deletable': deletable!,
    'id': id,
    if (kind != null) 'kind': kind!,
    'legacy': legacy,
    'name': name,
    if (owner != null) 'owner': owner!,
    if (people != null) 'people': people!.map((item) => item).toList(),
    if (restorableUntil != null)
      'restorable_until': restorableUntil!.toUtc().toIso8601String(),
    'revision': revision,
    if (seenBy != null) 'seen_by': seenBy!,
    if (tasks != null) 'tasks': tasks!,
  };
}

class TaskListPage {
  const TaskListPage({required this.items, required this.nextCursor});

  factory TaskListPage.fromJson(Map<String, dynamic> json) => TaskListPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => TaskList.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<TaskList> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    'next_cursor': nextCursor,
  };
}

/// The body of `PUT /household/modules/{id}`.
class Toggle {
  const Toggle({required this.enabled});

  factory Toggle.fromJson(Map<String, dynamic> json) =>
      Toggle(enabled: json['enabled'] as bool);

  final bool enabled;
  Map<String, dynamic> toJson() => {'enabled': enabled};
}

/// Caller-visible track metadata and its Files source.
class TrackDetail {
  const TrackDetail({
    this.album,
    required this.artists,
    this.bitrateKbps,
    this.codec,
    this.disc,
    this.durationMs,
    required this.file,
    required this.fileName,
    required this.genres,
    required this.id,
    required this.mime,
    required this.revision,
    required this.size,
    required this.title,
    this.track,
    this.year,
  });

  factory TrackDetail.fromJson(Map<String, dynamic> json) => TrackDetail(
    album: json['album'] == null
        ? null
        : AlbumCredit.fromJson(json['album'] as Map<String, dynamic>),
    artists: (json['artists'] as List<dynamic>)
        .map((item) => ArtistCredit.fromJson(item as Map<String, dynamic>))
        .toList(),
    bitrateKbps: json['bitrate_kbps'] == null
        ? null
        : json['bitrate_kbps'] as int,
    codec: json['codec'] == null ? null : json['codec'] as String,
    disc: json['disc'] == null ? null : json['disc'] as int,
    durationMs: json['duration_ms'] == null ? null : json['duration_ms'] as int,
    file: json['file'] as String,
    fileName: json['file_name'] as String,
    genres: (json['genres'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    id: json['id'] as String,
    mime: json['mime'] as String,
    revision: json['revision'] as int,
    size: json['size'] as int,
    title: json['title'] as String,
    track: json['track'] == null ? null : json['track'] as int,
    year: json['year'] == null ? null : json['year'] as int,
  );

  final AlbumCredit? album;
  final List<ArtistCredit> artists;
  final int? bitrateKbps;
  final String? codec;
  final int? disc;
  final int? durationMs;
  final String file;
  final String fileName;
  final List<String> genres;
  final String id;
  final String mime;
  final int revision;
  final int size;
  final String title;
  final int? track;
  final int? year;
  Map<String, dynamic> toJson() => {
    if (album != null) 'album': album!.toJson(),
    'artists': artists.map((item) => item.toJson()).toList(),
    if (bitrateKbps != null) 'bitrate_kbps': bitrateKbps!,
    if (codec != null) 'codec': codec!,
    if (disc != null) 'disc': disc!,
    if (durationMs != null) 'duration_ms': durationMs!,
    'file': file,
    'file_name': fileName,
    'genres': genres.map((item) => item).toList(),
    'id': id,
    'mime': mime,
    'revision': revision,
    'size': size,
    'title': title,
    if (track != null) 'track': track!,
    if (year != null) 'year': year!,
  };
}

/// A page of caller-visible track summaries.
class TrackPage {
  const TrackPage({required this.items, this.nextCursor});

  factory TrackPage.fromJson(Map<String, dynamic> json) => TrackPage(
    items: (json['items'] as List<dynamic>)
        .map((item) => TrackSummary.fromJson(item as Map<String, dynamic>))
        .toList(),
    nextCursor: json['next_cursor'] == null
        ? null
        : json['next_cursor'] as String,
  );

  final List<TrackSummary> items;
  final String? nextCursor;
  Map<String, dynamic> toJson() => {
    'items': items.map((item) => item.toJson()).toList(),
    if (nextCursor != null) 'next_cursor': nextCursor!,
  };
}

/// One caller-visible track in a paginated response.
class TrackSummary {
  const TrackSummary({
    this.album,
    required this.artists,
    this.durationMs,
    required this.file,
    required this.fileName,
    required this.id,
    required this.mime,
    required this.size,
    required this.title,
  });

  factory TrackSummary.fromJson(Map<String, dynamic> json) => TrackSummary(
    album: json['album'] == null
        ? null
        : AlbumCredit.fromJson(json['album'] as Map<String, dynamic>),
    artists: (json['artists'] as List<dynamic>)
        .map((item) => ArtistCredit.fromJson(item as Map<String, dynamic>))
        .toList(),
    durationMs: json['duration_ms'] == null ? null : json['duration_ms'] as int,
    file: json['file'] as String,
    fileName: json['file_name'] as String,
    id: json['id'] as String,
    mime: json['mime'] as String,
    size: json['size'] as int,
    title: json['title'] as String,
  );

  final AlbumCredit? album;
  final List<ArtistCredit> artists;
  final int? durationMs;
  final String file;
  final String fileName;
  final String id;
  final String mime;
  final int size;
  final String title;
  Map<String, dynamic> toJson() => {
    if (album != null) 'album': album!.toJson(),
    'artists': artists.map((item) => item.toJson()).toList(),
    if (durationMs != null) 'duration_ms': durationMs!,
    'file': file,
    'file_name': fileName,
    'id': id,
    'mime': mime,
    'size': size,
    'title': title,
  };
}

/// What the shell loads a module's web UI from.
class UiBundle {
  const UiBundle({
    required this.accepts,
    required this.backgrounds,
    required this.contract,
    required this.css,
    required this.entry,
    required this.runtime,
    required this.windows,
  });

  factory UiBundle.fromJson(Map<String, dynamic> json) => UiBundle(
    accepts: (json['accepts'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    backgrounds: (json['backgrounds'] as List<dynamic>)
        .map(
          (item) => UiBundleBackground.fromJson(item as Map<String, dynamic>),
        )
        .toList(),
    contract: json['contract'] as String,
    css: (json['css'] as List<dynamic>).map((item) => item as String).toList(),
    entry: json['entry'] as String,
    runtime: json['runtime'] as String,
    windows: UiBundleWindows.fromJson(json['windows'] as Map<String, dynamic>),
  );

  final List<String> accepts;
  final List<UiBundleBackground> backgrounds;
  final String contract;
  final List<String> css;
  final String entry;
  final String runtime;
  final UiBundleWindows windows;
  Map<String, dynamic> toJson() => {
    'accepts': accepts.map((item) => item).toList(),
    'backgrounds': backgrounds.map((item) => item.toJson()).toList(),
    'contract': contract,
    'css': css.map((item) => item).toList(),
    'entry': entry,
    'runtime': runtime,
    'windows': windows.toJson(),
  };
}

/// A surface that runs without a window, such as a mini-player.
class UiBundleBackground {
  const UiBundleBackground({
    required this.autostart,
    required this.id,
    required this.slot,
    required this.title,
  });

  factory UiBundleBackground.fromJson(Map<String, dynamic> json) =>
      UiBundleBackground(
        autostart: json['autostart'] as bool,
        id: json['id'] as String,
        slot: json['slot'] as String,
        title: json['title'] as String,
      );

  final bool autostart;
  final String id;
  final String slot;
  final String title;
  Map<String, dynamic> toJson() => {
    'autostart': autostart,
    'id': id,
    'slot': slot,
    'title': title,
  };
}

/// How a module's windows open; sizes are width and height in CSS pixels.
class UiBundleWindows {
  const UiBundleWindows({this.defaultSize, this.minSize, required this.multi});

  factory UiBundleWindows.fromJson(Map<String, dynamic> json) =>
      UiBundleWindows(
        defaultSize: json['default_size'] == null
            ? null
            : (json['default_size'] as List<dynamic>)
                  .map((item) => item as int)
                  .toList(),
        minSize: json['min_size'] == null
            ? null
            : (json['min_size'] as List<dynamic>)
                  .map((item) => item as int)
                  .toList(),
        multi: json['multi'] as bool,
      );

  final List<int>? defaultSize;
  final List<int>? minSize;
  final bool multi;
  Map<String, dynamic> toJson() => {
    if (defaultSize != null)
      'default_size': defaultSize!.map((item) => item).toList(),
    if (minSize != null) 'min_size': minSize!.map((item) => item).toList(),
    'multi': multi,
  };
}

class UiDesktop {
  const UiDesktop({
    required this.dock,
    required this.focused,
    required this.order,
    required this.preferences,
    required this.v,
    required this.windows,
    this.etag,
  });

  factory UiDesktop.fromJson(Map<String, dynamic> json) => UiDesktop(
    dock: UiDesktopDock.fromJson(json['dock'] as Map<String, dynamic>),
    focused: json['focused'] == null ? null : json['focused'] as String,
    order: (json['order'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    preferences: UiDesktopPreferences.fromJson(
      json['preferences'] as Map<String, dynamic>,
    ),
    v: json['v'] as int,
    windows: (json['windows'] as List<dynamic>)
        .map((item) => UiDesktopWindow.fromJson(item as Map<String, dynamic>))
        .toList(),
    etag: json['etag'] == null ? null : json['etag'] as String,
  );

  final UiDesktopDock dock;
  final String? focused;
  final List<String> order;
  final UiDesktopPreferences preferences;
  final int v;
  final List<UiDesktopWindow> windows;
  final String? etag;
  Map<String, dynamic> toJson() => {
    'dock': dock.toJson(),
    'focused': focused,
    'order': order.map((item) => item).toList(),
    'preferences': preferences.toJson(),
    'v': v,
    'windows': windows.map((item) => item.toJson()).toList(),
  };
}

enum UiDesktopContrast {
  system('system'),
  more('more');

  const UiDesktopContrast(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static UiDesktopContrast fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown UiDesktopContrast: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

class UiDesktopDock {
  const UiDesktopDock({required this.pinned, required this.position});

  factory UiDesktopDock.fromJson(Map<String, dynamic> json) => UiDesktopDock(
    pinned: (json['pinned'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    position: UiDesktopDockPosition.fromJson(json['position'] as String),
  );

  final List<String> pinned;
  final UiDesktopDockPosition position;
  Map<String, dynamic> toJson() => {
    'pinned': pinned.map((item) => item).toList(),
    'position': position.toJson(),
  };
}

enum UiDesktopDockPosition {
  bottom('bottom'),
  left('left'),
  right('right');

  const UiDesktopDockPosition(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static UiDesktopDockPosition fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () =>
        throw FormatException('Unknown UiDesktopDockPosition: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

enum UiDesktopMotion {
  system('system'),
  reduced('reduced');

  const UiDesktopMotion(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static UiDesktopMotion fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown UiDesktopMotion: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

class UiDesktopPreferences {
  const UiDesktopPreferences({
    required this.contrast,
    required this.motion,
    required this.theme,
  });

  factory UiDesktopPreferences.fromJson(Map<String, dynamic> json) =>
      UiDesktopPreferences(
        contrast: UiDesktopContrast.fromJson(json['contrast'] as String),
        motion: UiDesktopMotion.fromJson(json['motion'] as String),
        theme: UiDesktopTheme.fromJson(json['theme'] as String),
      );

  final UiDesktopContrast contrast;
  final UiDesktopMotion motion;
  final UiDesktopTheme theme;
  Map<String, dynamic> toJson() => {
    'contrast': contrast.toJson(),
    'motion': motion.toJson(),
    'theme': theme.toJson(),
  };
}

enum UiDesktopSnap {
  left('left'),
  right('right'),
  topLeft('top-left'),
  topRight('top-right'),
  bottomLeft('bottom-left'),
  bottomRight('bottom-right'),
  maximized('maximized');

  const UiDesktopSnap(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static UiDesktopSnap fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown UiDesktopSnap: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

enum UiDesktopTheme {
  system('system'),
  light('light'),
  dark('dark');

  const UiDesktopTheme(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static UiDesktopTheme fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown UiDesktopTheme: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

class UiDesktopWindow {
  const UiDesktopWindow({
    required this.app,
    required this.h,
    required this.id,
    required this.route,
    required this.snap,
    required this.state,
    required this.w,
    required this.x,
    required this.y,
  });

  factory UiDesktopWindow.fromJson(Map<String, dynamic> json) =>
      UiDesktopWindow(
        app: json['app'] as String,
        h: json['h'] as int,
        id: json['id'] as String,
        route: json['route'] as String,
        snap: json['snap'] == null
            ? null
            : UiDesktopSnap.fromJson(json['snap'] as String),
        state: UiDesktopWindowState.fromJson(json['state'] as String),
        w: json['w'] as int,
        x: json['x'] as int,
        y: json['y'] as int,
      );

  final String app;
  final int h;
  final String id;
  final String route;
  final UiDesktopSnap? snap;
  final UiDesktopWindowState state;
  final int w;
  final int x;
  final int y;
  Map<String, dynamic> toJson() => {
    'app': app,
    'h': h,
    'id': id,
    'route': route,
    'snap': snap?.toJson(),
    'state': state.toJson(),
    'w': w,
    'x': x,
    'y': y,
  };
}

enum UiDesktopWindowState {
  normal('normal'),
  minimized('minimized');

  const UiDesktopWindowState(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static UiDesktopWindowState fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown UiDesktopWindowState: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

/// The features the server offers, from discovery (design D6).
class UiFeatures {
  const UiFeatures({
    required this.notifications,
    required this.semanticSearch,
    required this.webPush,
  });

  factory UiFeatures.fromJson(Map<String, dynamic> json) => UiFeatures(
    notifications: json['notifications'] as bool,
    semanticSearch: json['semantic_search'] as bool,
    webPush: json['web_push'] as bool,
  );

  final bool notifications;
  final bool semanticSearch;
  final bool webPush;
  Map<String, dynamic> toJson() => {
    'notifications': notifications,
    'semantic_search': semanticSearch,
    'web_push': webPush,
  };
}

/// The caller's household.
class UiHousehold {
  const UiHousehold({required this.id, required this.name});

  factory UiHousehold.fromJson(Map<String, dynamic> json) =>
      UiHousehold(id: json['id'] as String, name: json['name'] as String);

  final String id;
  final String name;
  Map<String, dynamic> toJson() => {'id': id, 'name': name};
}

/// The import map of the shell's build.
class UiImportMap {
  const UiImportMap({required this.imports});

  factory UiImportMap.fromJson(Map<String, dynamic> json) => UiImportMap(
    imports: (json['imports'] as Map<String, dynamic>).map(
      (key, item) => MapEntry(key, item as String),
    ),
  );

  final Map<String, String> imports;
  Map<String, dynamic> toJson() => {
    'imports': imports.map((key, item) => MapEntry(key, item)),
  };
}

/// One enabled module.
class UiModule {
  const UiModule({
    this.appOf,
    required this.authorized,
    this.backgroundActivity,
    this.bundle,
    required this.contentReads,
    required this.id,
    this.reason,
    required this.surface,
    required this.version,
  });

  factory UiModule.fromJson(Map<String, dynamic> json) => UiModule(
    appOf: json['app_of'] == null ? null : json['app_of'] as String,
    authorized: json['authorized'] as bool,
    backgroundActivity: json['background_activity'] == null
        ? null
        : BackgroundActivityProvider.fromJson(
            json['background_activity'] as Map<String, dynamic>,
          ),
    bundle: json['bundle'] == null
        ? null
        : UiBundle.fromJson(json['bundle'] as Map<String, dynamic>),
    contentReads: (json['content_reads'] as List<dynamic>)
        .map((item) => item as String)
        .toList(),
    id: json['id'] as String,
    reason: json['reason'] == null ? null : json['reason'] as String,
    surface: ClientSurface.fromJson(json['surface'] as Map<String, dynamic>),
    version: json['version'] as String,
  );

  final String? appOf;
  final bool authorized;
  final BackgroundActivityProvider? backgroundActivity;
  final UiBundle? bundle;
  final List<String> contentReads;
  final String id;
  final String? reason;
  final ClientSurface surface;
  final String version;
  Map<String, dynamic> toJson() => {
    if (appOf != null) 'app_of': appOf!,
    'authorized': authorized,
    if (backgroundActivity != null)
      'background_activity': backgroundActivity!.toJson(),
    if (bundle != null) 'bundle': bundle!.toJson(),
    'content_reads': contentReads.map((item) => item).toList(),
    'id': id,
    if (reason != null) 'reason': reason!,
    'surface': surface.toJson(),
    'version': version,
  };
}

/// The framework the shell shares with bundles.
class UiRuntime {
  const UiRuntime({required this.svelte});

  factory UiRuntime.fromJson(Map<String, dynamic> json) =>
      UiRuntime(svelte: json['svelte'] as String);

  final String svelte;
  Map<String, dynamic> toJson() => {'svelte': svelte};
}

/// Whether the update had a copy made first.
enum UpdateOutcome {
  copied('copied'),
  noDestination('no_destination'),
  withoutCopy('without_copy'),
  noStep('no_step');

  const UpdateOutcome(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static UpdateOutcome fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown UpdateOutcome: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}

class VersionText {
  const VersionText({this.text, required this.version});

  factory VersionText.fromJson(Map<String, dynamic> json) => VersionText(
    text: json['text'] == null ? null : json['text'] as String,
    version: json['version'] as int,
  );

  final String? text;
  final int version;
  Map<String, dynamic> toJson() => {
    if (text != null) 'text': text!,
    'version': version,
  };
}

class WeeklyChore {
  const WeeklyChore({
    required this.assignee,
    required this.dueOn,
    this.hasPhoneNotes,
    required this.id,
    this.repeatsOnPhone,
    this.revision,
    required this.title,
  });

  factory WeeklyChore.fromJson(Map<String, dynamic> json) => WeeklyChore(
    assignee: json['assignee'] == null ? null : json['assignee'] as String,
    dueOn: json['due_on'] as String,
    hasPhoneNotes: json['has_phone_notes'] == null
        ? null
        : json['has_phone_notes'] as bool,
    id: json['id'] as String,
    repeatsOnPhone: json['repeats_on_phone'] == null
        ? null
        : json['repeats_on_phone'] as bool,
    revision: json['revision'] == null ? null : json['revision'] as int,
    title: json['title'] as String,
  );

  final String? assignee;
  final String dueOn;
  final bool? hasPhoneNotes;
  final String id;
  final bool? repeatsOnPhone;
  final int? revision;
  final String title;
  Map<String, dynamic> toJson() => {
    'assignee': assignee,
    'due_on': dueOn,
    if (hasPhoneNotes != null) 'has_phone_notes': hasPhoneNotes!,
    'id': id,
    if (repeatsOnPhone != null) 'repeats_on_phone': repeatsOnPhone!,
    if (revision != null) 'revision': revision!,
    'title': title,
  };
}

/// Why an added folder is not offered, although nobody removed it.
enum Withheld {
  topFolderGone('top_folder_gone'),
  restored('restored');

  const Withheld(this.wire);

  /// The value as the server sends it.
  final String wire;

  /// Decodes a wire value.
  static Withheld fromJson(String value) => values.firstWhere(
    (item) => item.wire == value,
    orElse: () => throw FormatException('Unknown Withheld: $value'),
  );

  /// Encodes the wire value.
  String toJson() => wire;
}
