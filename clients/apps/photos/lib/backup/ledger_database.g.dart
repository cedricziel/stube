// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'ledger_database.dart';

// ignore_for_file: type=lint
class $DevicesTable extends Devices with TableInfo<$DevicesTable, DeviceRow> {
  @override
  final GeneratedDatabase attachedDatabase;
  final String? _alias;
  $DevicesTable(this.attachedDatabase, [this._alias]);
  static const VerificationMeta _idMeta = const VerificationMeta('id');
  @override
  late final GeneratedColumn<String> id = GeneratedColumn<String>(
    'id',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _serverMeta = const VerificationMeta('server');
  @override
  late final GeneratedColumn<String> server = GeneratedColumn<String>(
    'server',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _accountMeta = const VerificationMeta(
    'account',
  );
  @override
  late final GeneratedColumn<String> account = GeneratedColumn<String>(
    'account',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _householdMeta = const VerificationMeta(
    'household',
  );
  @override
  late final GeneratedColumn<String> household = GeneratedColumn<String>(
    'household',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _nameMeta = const VerificationMeta('name');
  @override
  late final GeneratedColumn<String> name = GeneratedColumn<String>(
    'name',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _rootFolderIdMeta = const VerificationMeta(
    'rootFolderId',
  );
  @override
  late final GeneratedColumn<String> rootFolderId = GeneratedColumn<String>(
    'root_folder_id',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _createdAtMeta = const VerificationMeta(
    'createdAt',
  );
  @override
  late final GeneratedColumn<int> createdAt = GeneratedColumn<int>(
    'created_at',
    aliasedName,
    false,
    type: DriftSqlType.int,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _storageScopeMeta = const VerificationMeta(
    'storageScope',
  );
  @override
  late final GeneratedColumn<String> storageScope = GeneratedColumn<String>(
    'storage_scope',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _storageRecheckAtMeta = const VerificationMeta(
    'storageRecheckAt',
  );
  @override
  late final GeneratedColumn<int> storageRecheckAt = GeneratedColumn<int>(
    'storage_recheck_at',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  @override
  List<GeneratedColumn> get $columns => [
    id,
    server,
    account,
    household,
    name,
    rootFolderId,
    createdAt,
    storageScope,
    storageRecheckAt,
  ];
  @override
  String get aliasedName => _alias ?? actualTableName;
  @override
  String get actualTableName => $name;
  static const String $name = 'device';
  @override
  VerificationContext validateIntegrity(
    Insertable<DeviceRow> instance, {
    bool isInserting = false,
  }) {
    final context = VerificationContext();
    final data = instance.toColumns(true);
    if (data.containsKey('id')) {
      context.handle(_idMeta, id.isAcceptableOrUnknown(data['id']!, _idMeta));
    } else if (isInserting) {
      context.missing(_idMeta);
    }
    if (data.containsKey('server')) {
      context.handle(
        _serverMeta,
        server.isAcceptableOrUnknown(data['server']!, _serverMeta),
      );
    } else if (isInserting) {
      context.missing(_serverMeta);
    }
    if (data.containsKey('account')) {
      context.handle(
        _accountMeta,
        account.isAcceptableOrUnknown(data['account']!, _accountMeta),
      );
    } else if (isInserting) {
      context.missing(_accountMeta);
    }
    if (data.containsKey('household')) {
      context.handle(
        _householdMeta,
        household.isAcceptableOrUnknown(data['household']!, _householdMeta),
      );
    } else if (isInserting) {
      context.missing(_householdMeta);
    }
    if (data.containsKey('name')) {
      context.handle(
        _nameMeta,
        name.isAcceptableOrUnknown(data['name']!, _nameMeta),
      );
    } else if (isInserting) {
      context.missing(_nameMeta);
    }
    if (data.containsKey('root_folder_id')) {
      context.handle(
        _rootFolderIdMeta,
        rootFolderId.isAcceptableOrUnknown(
          data['root_folder_id']!,
          _rootFolderIdMeta,
        ),
      );
    }
    if (data.containsKey('created_at')) {
      context.handle(
        _createdAtMeta,
        createdAt.isAcceptableOrUnknown(data['created_at']!, _createdAtMeta),
      );
    } else if (isInserting) {
      context.missing(_createdAtMeta);
    }
    if (data.containsKey('storage_scope')) {
      context.handle(
        _storageScopeMeta,
        storageScope.isAcceptableOrUnknown(
          data['storage_scope']!,
          _storageScopeMeta,
        ),
      );
    }
    if (data.containsKey('storage_recheck_at')) {
      context.handle(
        _storageRecheckAtMeta,
        storageRecheckAt.isAcceptableOrUnknown(
          data['storage_recheck_at']!,
          _storageRecheckAtMeta,
        ),
      );
    }
    return context;
  }

  @override
  Set<GeneratedColumn> get $primaryKey => {id};
  @override
  DeviceRow map(Map<String, dynamic> data, {String? tablePrefix}) {
    final effectivePrefix = tablePrefix != null ? '$tablePrefix.' : '';
    return DeviceRow(
      id: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}id'],
      )!,
      server: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}server'],
      )!,
      account: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}account'],
      )!,
      household: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}household'],
      )!,
      name: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}name'],
      )!,
      rootFolderId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}root_folder_id'],
      ),
      createdAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}created_at'],
      )!,
      storageScope: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}storage_scope'],
      ),
      storageRecheckAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}storage_recheck_at'],
      ),
    );
  }

  @override
  $DevicesTable createAlias(String alias) {
    return $DevicesTable(attachedDatabase, alias);
  }
}

class DeviceRow extends DataClass implements Insertable<DeviceRow> {
  /// The device's local id (app-generated).
  final String id;

  /// The server the account signed in to.
  final String server;

  /// The account's id on [server].
  final String account;

  /// The household the account backs up into.
  final String household;

  /// The device name shown to the person; names `Photos/<name>` on the server.
  final String name;

  /// `stube:files:folder:<uuid>` of `Photos/<device name>`.
  final String? rootFolderId;

  /// When the device was registered.
  final int createdAt;

  /// Which storage the server said is full (a `StorageScope` name) while a pause for it holds;
  /// empty otherwise. Added in schema 2.
  final String? storageScope;

  /// When the pause for a full store is looked at again, Unix milliseconds. Empty when there
  /// is no pause. Added in schema 2.
  final int? storageRecheckAt;
  const DeviceRow({
    required this.id,
    required this.server,
    required this.account,
    required this.household,
    required this.name,
    this.rootFolderId,
    required this.createdAt,
    this.storageScope,
    this.storageRecheckAt,
  });
  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    map['id'] = Variable<String>(id);
    map['server'] = Variable<String>(server);
    map['account'] = Variable<String>(account);
    map['household'] = Variable<String>(household);
    map['name'] = Variable<String>(name);
    if (!nullToAbsent || rootFolderId != null) {
      map['root_folder_id'] = Variable<String>(rootFolderId);
    }
    map['created_at'] = Variable<int>(createdAt);
    if (!nullToAbsent || storageScope != null) {
      map['storage_scope'] = Variable<String>(storageScope);
    }
    if (!nullToAbsent || storageRecheckAt != null) {
      map['storage_recheck_at'] = Variable<int>(storageRecheckAt);
    }
    return map;
  }

  DevicesCompanion toCompanion(bool nullToAbsent) {
    return DevicesCompanion(
      id: Value(id),
      server: Value(server),
      account: Value(account),
      household: Value(household),
      name: Value(name),
      rootFolderId: rootFolderId == null && nullToAbsent
          ? const Value.absent()
          : Value(rootFolderId),
      createdAt: Value(createdAt),
      storageScope: storageScope == null && nullToAbsent
          ? const Value.absent()
          : Value(storageScope),
      storageRecheckAt: storageRecheckAt == null && nullToAbsent
          ? const Value.absent()
          : Value(storageRecheckAt),
    );
  }

  factory DeviceRow.fromJson(
    Map<String, dynamic> json, {
    ValueSerializer? serializer,
  }) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return DeviceRow(
      id: serializer.fromJson<String>(json['id']),
      server: serializer.fromJson<String>(json['server']),
      account: serializer.fromJson<String>(json['account']),
      household: serializer.fromJson<String>(json['household']),
      name: serializer.fromJson<String>(json['name']),
      rootFolderId: serializer.fromJson<String?>(json['rootFolderId']),
      createdAt: serializer.fromJson<int>(json['createdAt']),
      storageScope: serializer.fromJson<String?>(json['storageScope']),
      storageRecheckAt: serializer.fromJson<int?>(json['storageRecheckAt']),
    );
  }
  @override
  Map<String, dynamic> toJson({ValueSerializer? serializer}) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return <String, dynamic>{
      'id': serializer.toJson<String>(id),
      'server': serializer.toJson<String>(server),
      'account': serializer.toJson<String>(account),
      'household': serializer.toJson<String>(household),
      'name': serializer.toJson<String>(name),
      'rootFolderId': serializer.toJson<String?>(rootFolderId),
      'createdAt': serializer.toJson<int>(createdAt),
      'storageScope': serializer.toJson<String?>(storageScope),
      'storageRecheckAt': serializer.toJson<int?>(storageRecheckAt),
    };
  }

  DeviceRow copyWith({
    String? id,
    String? server,
    String? account,
    String? household,
    String? name,
    Value<String?> rootFolderId = const Value.absent(),
    int? createdAt,
    Value<String?> storageScope = const Value.absent(),
    Value<int?> storageRecheckAt = const Value.absent(),
  }) => DeviceRow(
    id: id ?? this.id,
    server: server ?? this.server,
    account: account ?? this.account,
    household: household ?? this.household,
    name: name ?? this.name,
    rootFolderId: rootFolderId.present ? rootFolderId.value : this.rootFolderId,
    createdAt: createdAt ?? this.createdAt,
    storageScope: storageScope.present ? storageScope.value : this.storageScope,
    storageRecheckAt: storageRecheckAt.present
        ? storageRecheckAt.value
        : this.storageRecheckAt,
  );
  DeviceRow copyWithCompanion(DevicesCompanion data) {
    return DeviceRow(
      id: data.id.present ? data.id.value : this.id,
      server: data.server.present ? data.server.value : this.server,
      account: data.account.present ? data.account.value : this.account,
      household: data.household.present ? data.household.value : this.household,
      name: data.name.present ? data.name.value : this.name,
      rootFolderId: data.rootFolderId.present
          ? data.rootFolderId.value
          : this.rootFolderId,
      createdAt: data.createdAt.present ? data.createdAt.value : this.createdAt,
      storageScope: data.storageScope.present
          ? data.storageScope.value
          : this.storageScope,
      storageRecheckAt: data.storageRecheckAt.present
          ? data.storageRecheckAt.value
          : this.storageRecheckAt,
    );
  }

  @override
  String toString() {
    return (StringBuffer('DeviceRow(')
          ..write('id: $id, ')
          ..write('server: $server, ')
          ..write('account: $account, ')
          ..write('household: $household, ')
          ..write('name: $name, ')
          ..write('rootFolderId: $rootFolderId, ')
          ..write('createdAt: $createdAt, ')
          ..write('storageScope: $storageScope, ')
          ..write('storageRecheckAt: $storageRecheckAt')
          ..write(')'))
        .toString();
  }

  @override
  int get hashCode => Object.hash(
    id,
    server,
    account,
    household,
    name,
    rootFolderId,
    createdAt,
    storageScope,
    storageRecheckAt,
  );
  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      (other is DeviceRow &&
          other.id == this.id &&
          other.server == this.server &&
          other.account == this.account &&
          other.household == this.household &&
          other.name == this.name &&
          other.rootFolderId == this.rootFolderId &&
          other.createdAt == this.createdAt &&
          other.storageScope == this.storageScope &&
          other.storageRecheckAt == this.storageRecheckAt);
}

class DevicesCompanion extends UpdateCompanion<DeviceRow> {
  final Value<String> id;
  final Value<String> server;
  final Value<String> account;
  final Value<String> household;
  final Value<String> name;
  final Value<String?> rootFolderId;
  final Value<int> createdAt;
  final Value<String?> storageScope;
  final Value<int?> storageRecheckAt;
  final Value<int> rowid;
  const DevicesCompanion({
    this.id = const Value.absent(),
    this.server = const Value.absent(),
    this.account = const Value.absent(),
    this.household = const Value.absent(),
    this.name = const Value.absent(),
    this.rootFolderId = const Value.absent(),
    this.createdAt = const Value.absent(),
    this.storageScope = const Value.absent(),
    this.storageRecheckAt = const Value.absent(),
    this.rowid = const Value.absent(),
  });
  DevicesCompanion.insert({
    required String id,
    required String server,
    required String account,
    required String household,
    required String name,
    this.rootFolderId = const Value.absent(),
    required int createdAt,
    this.storageScope = const Value.absent(),
    this.storageRecheckAt = const Value.absent(),
    this.rowid = const Value.absent(),
  }) : id = Value(id),
       server = Value(server),
       account = Value(account),
       household = Value(household),
       name = Value(name),
       createdAt = Value(createdAt);
  static Insertable<DeviceRow> custom({
    Expression<String>? id,
    Expression<String>? server,
    Expression<String>? account,
    Expression<String>? household,
    Expression<String>? name,
    Expression<String>? rootFolderId,
    Expression<int>? createdAt,
    Expression<String>? storageScope,
    Expression<int>? storageRecheckAt,
    Expression<int>? rowid,
  }) {
    return RawValuesInsertable({
      if (id != null) 'id': id,
      if (server != null) 'server': server,
      if (account != null) 'account': account,
      if (household != null) 'household': household,
      if (name != null) 'name': name,
      if (rootFolderId != null) 'root_folder_id': rootFolderId,
      if (createdAt != null) 'created_at': createdAt,
      if (storageScope != null) 'storage_scope': storageScope,
      if (storageRecheckAt != null) 'storage_recheck_at': storageRecheckAt,
      if (rowid != null) 'rowid': rowid,
    });
  }

  DevicesCompanion copyWith({
    Value<String>? id,
    Value<String>? server,
    Value<String>? account,
    Value<String>? household,
    Value<String>? name,
    Value<String?>? rootFolderId,
    Value<int>? createdAt,
    Value<String?>? storageScope,
    Value<int?>? storageRecheckAt,
    Value<int>? rowid,
  }) {
    return DevicesCompanion(
      id: id ?? this.id,
      server: server ?? this.server,
      account: account ?? this.account,
      household: household ?? this.household,
      name: name ?? this.name,
      rootFolderId: rootFolderId ?? this.rootFolderId,
      createdAt: createdAt ?? this.createdAt,
      storageScope: storageScope ?? this.storageScope,
      storageRecheckAt: storageRecheckAt ?? this.storageRecheckAt,
      rowid: rowid ?? this.rowid,
    );
  }

  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    if (id.present) {
      map['id'] = Variable<String>(id.value);
    }
    if (server.present) {
      map['server'] = Variable<String>(server.value);
    }
    if (account.present) {
      map['account'] = Variable<String>(account.value);
    }
    if (household.present) {
      map['household'] = Variable<String>(household.value);
    }
    if (name.present) {
      map['name'] = Variable<String>(name.value);
    }
    if (rootFolderId.present) {
      map['root_folder_id'] = Variable<String>(rootFolderId.value);
    }
    if (createdAt.present) {
      map['created_at'] = Variable<int>(createdAt.value);
    }
    if (storageScope.present) {
      map['storage_scope'] = Variable<String>(storageScope.value);
    }
    if (storageRecheckAt.present) {
      map['storage_recheck_at'] = Variable<int>(storageRecheckAt.value);
    }
    if (rowid.present) {
      map['rowid'] = Variable<int>(rowid.value);
    }
    return map;
  }

  @override
  String toString() {
    return (StringBuffer('DevicesCompanion(')
          ..write('id: $id, ')
          ..write('server: $server, ')
          ..write('account: $account, ')
          ..write('household: $household, ')
          ..write('name: $name, ')
          ..write('rootFolderId: $rootFolderId, ')
          ..write('createdAt: $createdAt, ')
          ..write('storageScope: $storageScope, ')
          ..write('storageRecheckAt: $storageRecheckAt, ')
          ..write('rowid: $rowid')
          ..write(')'))
        .toString();
  }
}

class $AssetsTable extends Assets with TableInfo<$AssetsTable, AssetRow> {
  @override
  final GeneratedDatabase attachedDatabase;
  final String? _alias;
  $AssetsTable(this.attachedDatabase, [this._alias]);
  static const VerificationMeta _localIdMeta = const VerificationMeta(
    'localId',
  );
  @override
  late final GeneratedColumn<String> localId = GeneratedColumn<String>(
    'local_id',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _resourceMeta = const VerificationMeta(
    'resource',
  );
  @override
  late final GeneratedColumn<String> resource = GeneratedColumn<String>(
    'resource',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _deviceIdMeta = const VerificationMeta(
    'deviceId',
  );
  @override
  late final GeneratedColumn<String> deviceId = GeneratedColumn<String>(
    'device_id',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _modifiedAtMeta = const VerificationMeta(
    'modifiedAt',
  );
  @override
  late final GeneratedColumn<int> modifiedAt = GeneratedColumn<int>(
    'modified_at',
    aliasedName,
    false,
    type: DriftSqlType.int,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _sizeMeta = const VerificationMeta('size');
  @override
  late final GeneratedColumn<int> size = GeneratedColumn<int>(
    'size',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _blake3Meta = const VerificationMeta('blake3');
  @override
  late final GeneratedColumn<String> blake3 = GeneratedColumn<String>(
    'blake3',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _statusMeta = const VerificationMeta('status');
  @override
  late final GeneratedColumn<String> status = GeneratedColumn<String>(
    'status',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
    $customConstraints: 'NOT NULL CHECK (status IN (\'pending\', \'hashing\', \'uploading\', \'linking\', \'done\', \'skipped\', \'failed\'))',
  );
  static const VerificationMeta _attemptsMeta = const VerificationMeta(
    'attempts',
  );
  @override
  late final GeneratedColumn<int> attempts = GeneratedColumn<int>(
    'attempts',
    aliasedName,
    false,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
    defaultValue: const Constant(0),
  );
  static const VerificationMeta _lastProblemMeta = const VerificationMeta(
    'lastProblem',
  );
  @override
  late final GeneratedColumn<String> lastProblem = GeneratedColumn<String>(
    'last_problem',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _uploadUrlMeta = const VerificationMeta(
    'uploadUrl',
  );
  @override
  late final GeneratedColumn<String> uploadUrl = GeneratedColumn<String>(
    'upload_url',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _idemKeyMeta = const VerificationMeta(
    'idemKey',
  );
  @override
  late final GeneratedColumn<String> idemKey = GeneratedColumn<String>(
    'idem_key',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _uploadBlake3Meta = const VerificationMeta(
    'uploadBlake3',
  );
  @override
  late final GeneratedColumn<String> uploadBlake3 = GeneratedColumn<String>(
    'upload_blake3',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _uploadSizeMeta = const VerificationMeta(
    'uploadSize',
  );
  @override
  late final GeneratedColumn<int> uploadSize = GeneratedColumn<int>(
    'upload_size',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _fileIdMeta = const VerificationMeta('fileId');
  @override
  late final GeneratedColumn<String> fileId = GeneratedColumn<String>(
    'file_id',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _fileNameMeta = const VerificationMeta(
    'fileName',
  );
  @override
  late final GeneratedColumn<String> fileName = GeneratedColumn<String>(
    'file_name',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _fileBlake3Meta = const VerificationMeta(
    'fileBlake3',
  );
  @override
  late final GeneratedColumn<String> fileBlake3 = GeneratedColumn<String>(
    'file_blake3',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _fileSizeMeta = const VerificationMeta(
    'fileSize',
  );
  @override
  late final GeneratedColumn<int> fileSize = GeneratedColumn<int>(
    'file_size',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _takenAtMeta = const VerificationMeta(
    'takenAt',
  );
  @override
  late final GeneratedColumn<int> takenAt = GeneratedColumn<int>(
    'taken_at',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _retryNotBeforeMeta = const VerificationMeta(
    'retryNotBefore',
  );
  @override
  late final GeneratedColumn<int> retryNotBefore = GeneratedColumn<int>(
    'retry_not_before',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _sharedAlbumIdsMeta = const VerificationMeta(
    'sharedAlbumIds',
  );
  @override
  late final GeneratedColumn<String> sharedAlbumIds = GeneratedColumn<String>(
    'shared_album_ids',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _originalOnlyMeta = const VerificationMeta(
    'originalOnly',
  );
  @override
  late final GeneratedColumn<bool> originalOnly = GeneratedColumn<bool>(
    'original_only',
    aliasedName,
    true,
    type: DriftSqlType.bool,
    requiredDuringInsert: false,
    defaultConstraints: GeneratedColumn.constraintIsAlways(
      'CHECK ("original_only" IN (0, 1))',
    ),
  );
  @override
  List<GeneratedColumn> get $columns => [
    localId,
    resource,
    deviceId,
    modifiedAt,
    size,
    blake3,
    status,
    attempts,
    lastProblem,
    uploadUrl,
    idemKey,
    uploadBlake3,
    uploadSize,
    fileId,
    fileName,
    fileBlake3,
    fileSize,
    takenAt,
    retryNotBefore,
    sharedAlbumIds,
    originalOnly,
  ];
  @override
  String get aliasedName => _alias ?? actualTableName;
  @override
  String get actualTableName => $name;
  static const String $name = 'asset';
  @override
  VerificationContext validateIntegrity(
    Insertable<AssetRow> instance, {
    bool isInserting = false,
  }) {
    final context = VerificationContext();
    final data = instance.toColumns(true);
    if (data.containsKey('local_id')) {
      context.handle(
        _localIdMeta,
        localId.isAcceptableOrUnknown(data['local_id']!, _localIdMeta),
      );
    } else if (isInserting) {
      context.missing(_localIdMeta);
    }
    if (data.containsKey('resource')) {
      context.handle(
        _resourceMeta,
        resource.isAcceptableOrUnknown(data['resource']!, _resourceMeta),
      );
    } else if (isInserting) {
      context.missing(_resourceMeta);
    }
    if (data.containsKey('device_id')) {
      context.handle(
        _deviceIdMeta,
        deviceId.isAcceptableOrUnknown(data['device_id']!, _deviceIdMeta),
      );
    } else if (isInserting) {
      context.missing(_deviceIdMeta);
    }
    if (data.containsKey('modified_at')) {
      context.handle(
        _modifiedAtMeta,
        modifiedAt.isAcceptableOrUnknown(data['modified_at']!, _modifiedAtMeta),
      );
    } else if (isInserting) {
      context.missing(_modifiedAtMeta);
    }
    if (data.containsKey('size')) {
      context.handle(
        _sizeMeta,
        size.isAcceptableOrUnknown(data['size']!, _sizeMeta),
      );
    }
    if (data.containsKey('blake3')) {
      context.handle(
        _blake3Meta,
        blake3.isAcceptableOrUnknown(data['blake3']!, _blake3Meta),
      );
    }
    if (data.containsKey('status')) {
      context.handle(
        _statusMeta,
        status.isAcceptableOrUnknown(data['status']!, _statusMeta),
      );
    } else if (isInserting) {
      context.missing(_statusMeta);
    }
    if (data.containsKey('attempts')) {
      context.handle(
        _attemptsMeta,
        attempts.isAcceptableOrUnknown(data['attempts']!, _attemptsMeta),
      );
    }
    if (data.containsKey('last_problem')) {
      context.handle(
        _lastProblemMeta,
        lastProblem.isAcceptableOrUnknown(
          data['last_problem']!,
          _lastProblemMeta,
        ),
      );
    }
    if (data.containsKey('upload_url')) {
      context.handle(
        _uploadUrlMeta,
        uploadUrl.isAcceptableOrUnknown(data['upload_url']!, _uploadUrlMeta),
      );
    }
    if (data.containsKey('idem_key')) {
      context.handle(
        _idemKeyMeta,
        idemKey.isAcceptableOrUnknown(data['idem_key']!, _idemKeyMeta),
      );
    }
    if (data.containsKey('upload_blake3')) {
      context.handle(
        _uploadBlake3Meta,
        uploadBlake3.isAcceptableOrUnknown(
          data['upload_blake3']!,
          _uploadBlake3Meta,
        ),
      );
    }
    if (data.containsKey('upload_size')) {
      context.handle(
        _uploadSizeMeta,
        uploadSize.isAcceptableOrUnknown(data['upload_size']!, _uploadSizeMeta),
      );
    }
    if (data.containsKey('file_id')) {
      context.handle(
        _fileIdMeta,
        fileId.isAcceptableOrUnknown(data['file_id']!, _fileIdMeta),
      );
    }
    if (data.containsKey('file_name')) {
      context.handle(
        _fileNameMeta,
        fileName.isAcceptableOrUnknown(data['file_name']!, _fileNameMeta),
      );
    }
    if (data.containsKey('file_blake3')) {
      context.handle(
        _fileBlake3Meta,
        fileBlake3.isAcceptableOrUnknown(data['file_blake3']!, _fileBlake3Meta),
      );
    }
    if (data.containsKey('file_size')) {
      context.handle(
        _fileSizeMeta,
        fileSize.isAcceptableOrUnknown(data['file_size']!, _fileSizeMeta),
      );
    }
    if (data.containsKey('taken_at')) {
      context.handle(
        _takenAtMeta,
        takenAt.isAcceptableOrUnknown(data['taken_at']!, _takenAtMeta),
      );
    }
    if (data.containsKey('retry_not_before')) {
      context.handle(
        _retryNotBeforeMeta,
        retryNotBefore.isAcceptableOrUnknown(
          data['retry_not_before']!,
          _retryNotBeforeMeta,
        ),
      );
    }
    if (data.containsKey('shared_album_ids')) {
      context.handle(
        _sharedAlbumIdsMeta,
        sharedAlbumIds.isAcceptableOrUnknown(
          data['shared_album_ids']!,
          _sharedAlbumIdsMeta,
        ),
      );
    }
    if (data.containsKey('original_only')) {
      context.handle(
        _originalOnlyMeta,
        originalOnly.isAcceptableOrUnknown(
          data['original_only']!,
          _originalOnlyMeta,
        ),
      );
    }
    return context;
  }

  @override
  Set<GeneratedColumn> get $primaryKey => {deviceId, localId, resource};
  @override
  AssetRow map(Map<String, dynamic> data, {String? tablePrefix}) {
    final effectivePrefix = tablePrefix != null ? '$tablePrefix.' : '';
    return AssetRow(
      localId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}local_id'],
      )!,
      resource: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}resource'],
      )!,
      deviceId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}device_id'],
      )!,
      modifiedAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}modified_at'],
      )!,
      size: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}size'],
      ),
      blake3: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}blake3'],
      ),
      status: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}status'],
      )!,
      attempts: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}attempts'],
      )!,
      lastProblem: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}last_problem'],
      ),
      uploadUrl: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}upload_url'],
      ),
      idemKey: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}idem_key'],
      ),
      uploadBlake3: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}upload_blake3'],
      ),
      uploadSize: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}upload_size'],
      ),
      fileId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}file_id'],
      ),
      fileName: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}file_name'],
      ),
      fileBlake3: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}file_blake3'],
      ),
      fileSize: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}file_size'],
      ),
      takenAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}taken_at'],
      ),
      retryNotBefore: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}retry_not_before'],
      ),
      sharedAlbumIds: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}shared_album_ids'],
      ),
      originalOnly: attachedDatabase.typeMapping.read(
        DriftSqlType.bool,
        data['${effectivePrefix}original_only'],
      ),
    );
  }

  @override
  $AssetsTable createAlias(String alias) {
    return $AssetsTable(attachedDatabase, alias);
  }
}

class AssetRow extends DataClass implements Insertable<AssetRow> {
  /// The platform's asset id (`PHAsset.localIdentifier`, or MediaStore `_ID`
  /// plus volume).
  final String localId;

  /// Which resource of the asset: `photo`, `video`, `paired_video` or
  /// `alternate`.
  final String resource;

  /// The [Devices.id] this resource is backed up from.
  final String deviceId;

  /// The platform's last-modified time; a change makes the resource pending.
  final int modifiedAt;

  /// Byte length of the hashed content.
  final int? size;

  /// BLAKE3 of the hashed content.
  final String? blake3;

  /// One of [ledgerStatuses]; the database rejects anything else.
  final String status;

  /// Item-level failures counted so far.
  final int attempts;

  /// A problem code, never raw error text.
  final String? lastProblem;

  /// The resumable upload's URL, stored before the request is sent.
  final String? uploadUrl;

  /// The upload's idempotency key.
  final String? idemKey;

  /// BLAKE3 of the content [uploadUrl] and [idemKey] belong to. [blake3] is the
  /// latest fresh hash and may differ; an upload resumes only when they match.
  final String? uploadBlake3;

  /// Byte length of the content [uploadUrl] and [idemKey] belong to.
  final int? uploadSize;

  /// The Files entry this resource is linked to once done.
  final String? fileId;

  /// The name of that Files entry.
  final String? fileName;

  /// BLAKE3 of the content that Files entry holds. Set when the resource is
  /// done and kept when a modification resets the row, so a later hash can tell
  /// an edit (different content) from a metadata-only change (same content).
  final String? fileBlake3;

  /// Byte length of that content.
  final int? fileSize;

  /// When the media was taken.
  final int? takenAt;

  /// Before this time (Unix milliseconds) the server asked not to be sent this resource again
  /// (`Retry-After`, or the backoff). Any change of the row's state or content clears it, so a
  /// new generation never inherits it. Added in schema 2.
  final int? retryNotBefore;

  /// The ids of the iCloud Shared Albums the item was listed from, as a JSON list; empty for an
  /// item of the library itself. Added in schema 3.
  final String? sharedAlbumIds;

  /// Whether the content last hashed is the untouched resource of an edited item, because the
  /// phone has no edited version to copy (mobile-apps D6). A `done` row with it is backed up
  /// without its edit, and every later run tries the edit again. Added in schema 4.
  final bool? originalOnly;
  const AssetRow({
    required this.localId,
    required this.resource,
    required this.deviceId,
    required this.modifiedAt,
    this.size,
    this.blake3,
    required this.status,
    required this.attempts,
    this.lastProblem,
    this.uploadUrl,
    this.idemKey,
    this.uploadBlake3,
    this.uploadSize,
    this.fileId,
    this.fileName,
    this.fileBlake3,
    this.fileSize,
    this.takenAt,
    this.retryNotBefore,
    this.sharedAlbumIds,
    this.originalOnly,
  });
  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    map['local_id'] = Variable<String>(localId);
    map['resource'] = Variable<String>(resource);
    map['device_id'] = Variable<String>(deviceId);
    map['modified_at'] = Variable<int>(modifiedAt);
    if (!nullToAbsent || size != null) {
      map['size'] = Variable<int>(size);
    }
    if (!nullToAbsent || blake3 != null) {
      map['blake3'] = Variable<String>(blake3);
    }
    map['status'] = Variable<String>(status);
    map['attempts'] = Variable<int>(attempts);
    if (!nullToAbsent || lastProblem != null) {
      map['last_problem'] = Variable<String>(lastProblem);
    }
    if (!nullToAbsent || uploadUrl != null) {
      map['upload_url'] = Variable<String>(uploadUrl);
    }
    if (!nullToAbsent || idemKey != null) {
      map['idem_key'] = Variable<String>(idemKey);
    }
    if (!nullToAbsent || uploadBlake3 != null) {
      map['upload_blake3'] = Variable<String>(uploadBlake3);
    }
    if (!nullToAbsent || uploadSize != null) {
      map['upload_size'] = Variable<int>(uploadSize);
    }
    if (!nullToAbsent || fileId != null) {
      map['file_id'] = Variable<String>(fileId);
    }
    if (!nullToAbsent || fileName != null) {
      map['file_name'] = Variable<String>(fileName);
    }
    if (!nullToAbsent || fileBlake3 != null) {
      map['file_blake3'] = Variable<String>(fileBlake3);
    }
    if (!nullToAbsent || fileSize != null) {
      map['file_size'] = Variable<int>(fileSize);
    }
    if (!nullToAbsent || takenAt != null) {
      map['taken_at'] = Variable<int>(takenAt);
    }
    if (!nullToAbsent || retryNotBefore != null) {
      map['retry_not_before'] = Variable<int>(retryNotBefore);
    }
    if (!nullToAbsent || sharedAlbumIds != null) {
      map['shared_album_ids'] = Variable<String>(sharedAlbumIds);
    }
    if (!nullToAbsent || originalOnly != null) {
      map['original_only'] = Variable<bool>(originalOnly);
    }
    return map;
  }

  AssetsCompanion toCompanion(bool nullToAbsent) {
    return AssetsCompanion(
      localId: Value(localId),
      resource: Value(resource),
      deviceId: Value(deviceId),
      modifiedAt: Value(modifiedAt),
      size: size == null && nullToAbsent ? const Value.absent() : Value(size),
      blake3: blake3 == null && nullToAbsent
          ? const Value.absent()
          : Value(blake3),
      status: Value(status),
      attempts: Value(attempts),
      lastProblem: lastProblem == null && nullToAbsent
          ? const Value.absent()
          : Value(lastProblem),
      uploadUrl: uploadUrl == null && nullToAbsent
          ? const Value.absent()
          : Value(uploadUrl),
      idemKey: idemKey == null && nullToAbsent
          ? const Value.absent()
          : Value(idemKey),
      uploadBlake3: uploadBlake3 == null && nullToAbsent
          ? const Value.absent()
          : Value(uploadBlake3),
      uploadSize: uploadSize == null && nullToAbsent
          ? const Value.absent()
          : Value(uploadSize),
      fileId: fileId == null && nullToAbsent
          ? const Value.absent()
          : Value(fileId),
      fileName: fileName == null && nullToAbsent
          ? const Value.absent()
          : Value(fileName),
      fileBlake3: fileBlake3 == null && nullToAbsent
          ? const Value.absent()
          : Value(fileBlake3),
      fileSize: fileSize == null && nullToAbsent
          ? const Value.absent()
          : Value(fileSize),
      takenAt: takenAt == null && nullToAbsent
          ? const Value.absent()
          : Value(takenAt),
      retryNotBefore: retryNotBefore == null && nullToAbsent
          ? const Value.absent()
          : Value(retryNotBefore),
      sharedAlbumIds: sharedAlbumIds == null && nullToAbsent
          ? const Value.absent()
          : Value(sharedAlbumIds),
      originalOnly: originalOnly == null && nullToAbsent
          ? const Value.absent()
          : Value(originalOnly),
    );
  }

  factory AssetRow.fromJson(
    Map<String, dynamic> json, {
    ValueSerializer? serializer,
  }) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return AssetRow(
      localId: serializer.fromJson<String>(json['localId']),
      resource: serializer.fromJson<String>(json['resource']),
      deviceId: serializer.fromJson<String>(json['deviceId']),
      modifiedAt: serializer.fromJson<int>(json['modifiedAt']),
      size: serializer.fromJson<int?>(json['size']),
      blake3: serializer.fromJson<String?>(json['blake3']),
      status: serializer.fromJson<String>(json['status']),
      attempts: serializer.fromJson<int>(json['attempts']),
      lastProblem: serializer.fromJson<String?>(json['lastProblem']),
      uploadUrl: serializer.fromJson<String?>(json['uploadUrl']),
      idemKey: serializer.fromJson<String?>(json['idemKey']),
      uploadBlake3: serializer.fromJson<String?>(json['uploadBlake3']),
      uploadSize: serializer.fromJson<int?>(json['uploadSize']),
      fileId: serializer.fromJson<String?>(json['fileId']),
      fileName: serializer.fromJson<String?>(json['fileName']),
      fileBlake3: serializer.fromJson<String?>(json['fileBlake3']),
      fileSize: serializer.fromJson<int?>(json['fileSize']),
      takenAt: serializer.fromJson<int?>(json['takenAt']),
      retryNotBefore: serializer.fromJson<int?>(json['retryNotBefore']),
      sharedAlbumIds: serializer.fromJson<String?>(json['sharedAlbumIds']),
      originalOnly: serializer.fromJson<bool?>(json['originalOnly']),
    );
  }
  @override
  Map<String, dynamic> toJson({ValueSerializer? serializer}) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return <String, dynamic>{
      'localId': serializer.toJson<String>(localId),
      'resource': serializer.toJson<String>(resource),
      'deviceId': serializer.toJson<String>(deviceId),
      'modifiedAt': serializer.toJson<int>(modifiedAt),
      'size': serializer.toJson<int?>(size),
      'blake3': serializer.toJson<String?>(blake3),
      'status': serializer.toJson<String>(status),
      'attempts': serializer.toJson<int>(attempts),
      'lastProblem': serializer.toJson<String?>(lastProblem),
      'uploadUrl': serializer.toJson<String?>(uploadUrl),
      'idemKey': serializer.toJson<String?>(idemKey),
      'uploadBlake3': serializer.toJson<String?>(uploadBlake3),
      'uploadSize': serializer.toJson<int?>(uploadSize),
      'fileId': serializer.toJson<String?>(fileId),
      'fileName': serializer.toJson<String?>(fileName),
      'fileBlake3': serializer.toJson<String?>(fileBlake3),
      'fileSize': serializer.toJson<int?>(fileSize),
      'takenAt': serializer.toJson<int?>(takenAt),
      'retryNotBefore': serializer.toJson<int?>(retryNotBefore),
      'sharedAlbumIds': serializer.toJson<String?>(sharedAlbumIds),
      'originalOnly': serializer.toJson<bool?>(originalOnly),
    };
  }

  AssetRow copyWith({
    String? localId,
    String? resource,
    String? deviceId,
    int? modifiedAt,
    Value<int?> size = const Value.absent(),
    Value<String?> blake3 = const Value.absent(),
    String? status,
    int? attempts,
    Value<String?> lastProblem = const Value.absent(),
    Value<String?> uploadUrl = const Value.absent(),
    Value<String?> idemKey = const Value.absent(),
    Value<String?> uploadBlake3 = const Value.absent(),
    Value<int?> uploadSize = const Value.absent(),
    Value<String?> fileId = const Value.absent(),
    Value<String?> fileName = const Value.absent(),
    Value<String?> fileBlake3 = const Value.absent(),
    Value<int?> fileSize = const Value.absent(),
    Value<int?> takenAt = const Value.absent(),
    Value<int?> retryNotBefore = const Value.absent(),
    Value<String?> sharedAlbumIds = const Value.absent(),
    Value<bool?> originalOnly = const Value.absent(),
  }) => AssetRow(
    localId: localId ?? this.localId,
    resource: resource ?? this.resource,
    deviceId: deviceId ?? this.deviceId,
    modifiedAt: modifiedAt ?? this.modifiedAt,
    size: size.present ? size.value : this.size,
    blake3: blake3.present ? blake3.value : this.blake3,
    status: status ?? this.status,
    attempts: attempts ?? this.attempts,
    lastProblem: lastProblem.present ? lastProblem.value : this.lastProblem,
    uploadUrl: uploadUrl.present ? uploadUrl.value : this.uploadUrl,
    idemKey: idemKey.present ? idemKey.value : this.idemKey,
    uploadBlake3: uploadBlake3.present ? uploadBlake3.value : this.uploadBlake3,
    uploadSize: uploadSize.present ? uploadSize.value : this.uploadSize,
    fileId: fileId.present ? fileId.value : this.fileId,
    fileName: fileName.present ? fileName.value : this.fileName,
    fileBlake3: fileBlake3.present ? fileBlake3.value : this.fileBlake3,
    fileSize: fileSize.present ? fileSize.value : this.fileSize,
    takenAt: takenAt.present ? takenAt.value : this.takenAt,
    retryNotBefore: retryNotBefore.present
        ? retryNotBefore.value
        : this.retryNotBefore,
    sharedAlbumIds: sharedAlbumIds.present
        ? sharedAlbumIds.value
        : this.sharedAlbumIds,
    originalOnly: originalOnly.present ? originalOnly.value : this.originalOnly,
  );
  AssetRow copyWithCompanion(AssetsCompanion data) {
    return AssetRow(
      localId: data.localId.present ? data.localId.value : this.localId,
      resource: data.resource.present ? data.resource.value : this.resource,
      deviceId: data.deviceId.present ? data.deviceId.value : this.deviceId,
      modifiedAt: data.modifiedAt.present
          ? data.modifiedAt.value
          : this.modifiedAt,
      size: data.size.present ? data.size.value : this.size,
      blake3: data.blake3.present ? data.blake3.value : this.blake3,
      status: data.status.present ? data.status.value : this.status,
      attempts: data.attempts.present ? data.attempts.value : this.attempts,
      lastProblem: data.lastProblem.present
          ? data.lastProblem.value
          : this.lastProblem,
      uploadUrl: data.uploadUrl.present ? data.uploadUrl.value : this.uploadUrl,
      idemKey: data.idemKey.present ? data.idemKey.value : this.idemKey,
      uploadBlake3: data.uploadBlake3.present
          ? data.uploadBlake3.value
          : this.uploadBlake3,
      uploadSize: data.uploadSize.present
          ? data.uploadSize.value
          : this.uploadSize,
      fileId: data.fileId.present ? data.fileId.value : this.fileId,
      fileName: data.fileName.present ? data.fileName.value : this.fileName,
      fileBlake3: data.fileBlake3.present
          ? data.fileBlake3.value
          : this.fileBlake3,
      fileSize: data.fileSize.present ? data.fileSize.value : this.fileSize,
      takenAt: data.takenAt.present ? data.takenAt.value : this.takenAt,
      retryNotBefore: data.retryNotBefore.present
          ? data.retryNotBefore.value
          : this.retryNotBefore,
      sharedAlbumIds: data.sharedAlbumIds.present
          ? data.sharedAlbumIds.value
          : this.sharedAlbumIds,
      originalOnly: data.originalOnly.present
          ? data.originalOnly.value
          : this.originalOnly,
    );
  }

  @override
  String toString() {
    return (StringBuffer('AssetRow(')
          ..write('localId: $localId, ')
          ..write('resource: $resource, ')
          ..write('deviceId: $deviceId, ')
          ..write('modifiedAt: $modifiedAt, ')
          ..write('size: $size, ')
          ..write('blake3: $blake3, ')
          ..write('status: $status, ')
          ..write('attempts: $attempts, ')
          ..write('lastProblem: $lastProblem, ')
          ..write('uploadUrl: $uploadUrl, ')
          ..write('idemKey: $idemKey, ')
          ..write('uploadBlake3: $uploadBlake3, ')
          ..write('uploadSize: $uploadSize, ')
          ..write('fileId: $fileId, ')
          ..write('fileName: $fileName, ')
          ..write('fileBlake3: $fileBlake3, ')
          ..write('fileSize: $fileSize, ')
          ..write('takenAt: $takenAt, ')
          ..write('retryNotBefore: $retryNotBefore, ')
          ..write('sharedAlbumIds: $sharedAlbumIds, ')
          ..write('originalOnly: $originalOnly')
          ..write(')'))
        .toString();
  }

  @override
  int get hashCode => Object.hashAll([
    localId,
    resource,
    deviceId,
    modifiedAt,
    size,
    blake3,
    status,
    attempts,
    lastProblem,
    uploadUrl,
    idemKey,
    uploadBlake3,
    uploadSize,
    fileId,
    fileName,
    fileBlake3,
    fileSize,
    takenAt,
    retryNotBefore,
    sharedAlbumIds,
    originalOnly,
  ]);
  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      (other is AssetRow &&
          other.localId == this.localId &&
          other.resource == this.resource &&
          other.deviceId == this.deviceId &&
          other.modifiedAt == this.modifiedAt &&
          other.size == this.size &&
          other.blake3 == this.blake3 &&
          other.status == this.status &&
          other.attempts == this.attempts &&
          other.lastProblem == this.lastProblem &&
          other.uploadUrl == this.uploadUrl &&
          other.idemKey == this.idemKey &&
          other.uploadBlake3 == this.uploadBlake3 &&
          other.uploadSize == this.uploadSize &&
          other.fileId == this.fileId &&
          other.fileName == this.fileName &&
          other.fileBlake3 == this.fileBlake3 &&
          other.fileSize == this.fileSize &&
          other.takenAt == this.takenAt &&
          other.retryNotBefore == this.retryNotBefore &&
          other.sharedAlbumIds == this.sharedAlbumIds &&
          other.originalOnly == this.originalOnly);
}

class AssetsCompanion extends UpdateCompanion<AssetRow> {
  final Value<String> localId;
  final Value<String> resource;
  final Value<String> deviceId;
  final Value<int> modifiedAt;
  final Value<int?> size;
  final Value<String?> blake3;
  final Value<String> status;
  final Value<int> attempts;
  final Value<String?> lastProblem;
  final Value<String?> uploadUrl;
  final Value<String?> idemKey;
  final Value<String?> uploadBlake3;
  final Value<int?> uploadSize;
  final Value<String?> fileId;
  final Value<String?> fileName;
  final Value<String?> fileBlake3;
  final Value<int?> fileSize;
  final Value<int?> takenAt;
  final Value<int?> retryNotBefore;
  final Value<String?> sharedAlbumIds;
  final Value<bool?> originalOnly;
  final Value<int> rowid;
  const AssetsCompanion({
    this.localId = const Value.absent(),
    this.resource = const Value.absent(),
    this.deviceId = const Value.absent(),
    this.modifiedAt = const Value.absent(),
    this.size = const Value.absent(),
    this.blake3 = const Value.absent(),
    this.status = const Value.absent(),
    this.attempts = const Value.absent(),
    this.lastProblem = const Value.absent(),
    this.uploadUrl = const Value.absent(),
    this.idemKey = const Value.absent(),
    this.uploadBlake3 = const Value.absent(),
    this.uploadSize = const Value.absent(),
    this.fileId = const Value.absent(),
    this.fileName = const Value.absent(),
    this.fileBlake3 = const Value.absent(),
    this.fileSize = const Value.absent(),
    this.takenAt = const Value.absent(),
    this.retryNotBefore = const Value.absent(),
    this.sharedAlbumIds = const Value.absent(),
    this.originalOnly = const Value.absent(),
    this.rowid = const Value.absent(),
  });
  AssetsCompanion.insert({
    required String localId,
    required String resource,
    required String deviceId,
    required int modifiedAt,
    this.size = const Value.absent(),
    this.blake3 = const Value.absent(),
    required String status,
    this.attempts = const Value.absent(),
    this.lastProblem = const Value.absent(),
    this.uploadUrl = const Value.absent(),
    this.idemKey = const Value.absent(),
    this.uploadBlake3 = const Value.absent(),
    this.uploadSize = const Value.absent(),
    this.fileId = const Value.absent(),
    this.fileName = const Value.absent(),
    this.fileBlake3 = const Value.absent(),
    this.fileSize = const Value.absent(),
    this.takenAt = const Value.absent(),
    this.retryNotBefore = const Value.absent(),
    this.sharedAlbumIds = const Value.absent(),
    this.originalOnly = const Value.absent(),
    this.rowid = const Value.absent(),
  }) : localId = Value(localId),
       resource = Value(resource),
       deviceId = Value(deviceId),
       modifiedAt = Value(modifiedAt),
       status = Value(status);
  static Insertable<AssetRow> custom({
    Expression<String>? localId,
    Expression<String>? resource,
    Expression<String>? deviceId,
    Expression<int>? modifiedAt,
    Expression<int>? size,
    Expression<String>? blake3,
    Expression<String>? status,
    Expression<int>? attempts,
    Expression<String>? lastProblem,
    Expression<String>? uploadUrl,
    Expression<String>? idemKey,
    Expression<String>? uploadBlake3,
    Expression<int>? uploadSize,
    Expression<String>? fileId,
    Expression<String>? fileName,
    Expression<String>? fileBlake3,
    Expression<int>? fileSize,
    Expression<int>? takenAt,
    Expression<int>? retryNotBefore,
    Expression<String>? sharedAlbumIds,
    Expression<bool>? originalOnly,
    Expression<int>? rowid,
  }) {
    return RawValuesInsertable({
      if (localId != null) 'local_id': localId,
      if (resource != null) 'resource': resource,
      if (deviceId != null) 'device_id': deviceId,
      if (modifiedAt != null) 'modified_at': modifiedAt,
      if (size != null) 'size': size,
      if (blake3 != null) 'blake3': blake3,
      if (status != null) 'status': status,
      if (attempts != null) 'attempts': attempts,
      if (lastProblem != null) 'last_problem': lastProblem,
      if (uploadUrl != null) 'upload_url': uploadUrl,
      if (idemKey != null) 'idem_key': idemKey,
      if (uploadBlake3 != null) 'upload_blake3': uploadBlake3,
      if (uploadSize != null) 'upload_size': uploadSize,
      if (fileId != null) 'file_id': fileId,
      if (fileName != null) 'file_name': fileName,
      if (fileBlake3 != null) 'file_blake3': fileBlake3,
      if (fileSize != null) 'file_size': fileSize,
      if (takenAt != null) 'taken_at': takenAt,
      if (retryNotBefore != null) 'retry_not_before': retryNotBefore,
      if (sharedAlbumIds != null) 'shared_album_ids': sharedAlbumIds,
      if (originalOnly != null) 'original_only': originalOnly,
      if (rowid != null) 'rowid': rowid,
    });
  }

  AssetsCompanion copyWith({
    Value<String>? localId,
    Value<String>? resource,
    Value<String>? deviceId,
    Value<int>? modifiedAt,
    Value<int?>? size,
    Value<String?>? blake3,
    Value<String>? status,
    Value<int>? attempts,
    Value<String?>? lastProblem,
    Value<String?>? uploadUrl,
    Value<String?>? idemKey,
    Value<String?>? uploadBlake3,
    Value<int?>? uploadSize,
    Value<String?>? fileId,
    Value<String?>? fileName,
    Value<String?>? fileBlake3,
    Value<int?>? fileSize,
    Value<int?>? takenAt,
    Value<int?>? retryNotBefore,
    Value<String?>? sharedAlbumIds,
    Value<bool?>? originalOnly,
    Value<int>? rowid,
  }) {
    return AssetsCompanion(
      localId: localId ?? this.localId,
      resource: resource ?? this.resource,
      deviceId: deviceId ?? this.deviceId,
      modifiedAt: modifiedAt ?? this.modifiedAt,
      size: size ?? this.size,
      blake3: blake3 ?? this.blake3,
      status: status ?? this.status,
      attempts: attempts ?? this.attempts,
      lastProblem: lastProblem ?? this.lastProblem,
      uploadUrl: uploadUrl ?? this.uploadUrl,
      idemKey: idemKey ?? this.idemKey,
      uploadBlake3: uploadBlake3 ?? this.uploadBlake3,
      uploadSize: uploadSize ?? this.uploadSize,
      fileId: fileId ?? this.fileId,
      fileName: fileName ?? this.fileName,
      fileBlake3: fileBlake3 ?? this.fileBlake3,
      fileSize: fileSize ?? this.fileSize,
      takenAt: takenAt ?? this.takenAt,
      retryNotBefore: retryNotBefore ?? this.retryNotBefore,
      sharedAlbumIds: sharedAlbumIds ?? this.sharedAlbumIds,
      originalOnly: originalOnly ?? this.originalOnly,
      rowid: rowid ?? this.rowid,
    );
  }

  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    if (localId.present) {
      map['local_id'] = Variable<String>(localId.value);
    }
    if (resource.present) {
      map['resource'] = Variable<String>(resource.value);
    }
    if (deviceId.present) {
      map['device_id'] = Variable<String>(deviceId.value);
    }
    if (modifiedAt.present) {
      map['modified_at'] = Variable<int>(modifiedAt.value);
    }
    if (size.present) {
      map['size'] = Variable<int>(size.value);
    }
    if (blake3.present) {
      map['blake3'] = Variable<String>(blake3.value);
    }
    if (status.present) {
      map['status'] = Variable<String>(status.value);
    }
    if (attempts.present) {
      map['attempts'] = Variable<int>(attempts.value);
    }
    if (lastProblem.present) {
      map['last_problem'] = Variable<String>(lastProblem.value);
    }
    if (uploadUrl.present) {
      map['upload_url'] = Variable<String>(uploadUrl.value);
    }
    if (idemKey.present) {
      map['idem_key'] = Variable<String>(idemKey.value);
    }
    if (uploadBlake3.present) {
      map['upload_blake3'] = Variable<String>(uploadBlake3.value);
    }
    if (uploadSize.present) {
      map['upload_size'] = Variable<int>(uploadSize.value);
    }
    if (fileId.present) {
      map['file_id'] = Variable<String>(fileId.value);
    }
    if (fileName.present) {
      map['file_name'] = Variable<String>(fileName.value);
    }
    if (fileBlake3.present) {
      map['file_blake3'] = Variable<String>(fileBlake3.value);
    }
    if (fileSize.present) {
      map['file_size'] = Variable<int>(fileSize.value);
    }
    if (takenAt.present) {
      map['taken_at'] = Variable<int>(takenAt.value);
    }
    if (retryNotBefore.present) {
      map['retry_not_before'] = Variable<int>(retryNotBefore.value);
    }
    if (sharedAlbumIds.present) {
      map['shared_album_ids'] = Variable<String>(sharedAlbumIds.value);
    }
    if (originalOnly.present) {
      map['original_only'] = Variable<bool>(originalOnly.value);
    }
    if (rowid.present) {
      map['rowid'] = Variable<int>(rowid.value);
    }
    return map;
  }

  @override
  String toString() {
    return (StringBuffer('AssetsCompanion(')
          ..write('localId: $localId, ')
          ..write('resource: $resource, ')
          ..write('deviceId: $deviceId, ')
          ..write('modifiedAt: $modifiedAt, ')
          ..write('size: $size, ')
          ..write('blake3: $blake3, ')
          ..write('status: $status, ')
          ..write('attempts: $attempts, ')
          ..write('lastProblem: $lastProblem, ')
          ..write('uploadUrl: $uploadUrl, ')
          ..write('idemKey: $idemKey, ')
          ..write('uploadBlake3: $uploadBlake3, ')
          ..write('uploadSize: $uploadSize, ')
          ..write('fileId: $fileId, ')
          ..write('fileName: $fileName, ')
          ..write('fileBlake3: $fileBlake3, ')
          ..write('fileSize: $fileSize, ')
          ..write('takenAt: $takenAt, ')
          ..write('retryNotBefore: $retryNotBefore, ')
          ..write('sharedAlbumIds: $sharedAlbumIds, ')
          ..write('originalOnly: $originalOnly, ')
          ..write('rowid: $rowid')
          ..write(')'))
        .toString();
  }
}

class $RunsTable extends Runs with TableInfo<$RunsTable, RunRow> {
  @override
  final GeneratedDatabase attachedDatabase;
  final String? _alias;
  $RunsTable(this.attachedDatabase, [this._alias]);
  static const VerificationMeta _idMeta = const VerificationMeta('id');
  @override
  late final GeneratedColumn<int> id = GeneratedColumn<int>(
    'id',
    aliasedName,
    false,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _startedAtMeta = const VerificationMeta(
    'startedAt',
  );
  @override
  late final GeneratedColumn<int> startedAt = GeneratedColumn<int>(
    'started_at',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _endedAtMeta = const VerificationMeta(
    'endedAt',
  );
  @override
  late final GeneratedColumn<int> endedAt = GeneratedColumn<int>(
    'ended_at',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _triggerMeta = const VerificationMeta(
    'trigger',
  );
  @override
  late final GeneratedColumn<String> trigger = GeneratedColumn<String>(
    'trigger',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _uploadedMeta = const VerificationMeta(
    'uploaded',
  );
  @override
  late final GeneratedColumn<int> uploaded = GeneratedColumn<int>(
    'uploaded',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _skippedMeta = const VerificationMeta(
    'skipped',
  );
  @override
  late final GeneratedColumn<int> skipped = GeneratedColumn<int>(
    'skipped',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _failedMeta = const VerificationMeta('failed');
  @override
  late final GeneratedColumn<int> failed = GeneratedColumn<int>(
    'failed',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _bytesMeta = const VerificationMeta('bytes');
  @override
  late final GeneratedColumn<int> bytes = GeneratedColumn<int>(
    'bytes',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _stopReasonMeta = const VerificationMeta(
    'stopReason',
  );
  @override
  late final GeneratedColumn<String> stopReason = GeneratedColumn<String>(
    'stop_reason',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  @override
  List<GeneratedColumn> get $columns => [
    id,
    startedAt,
    endedAt,
    trigger,
    uploaded,
    skipped,
    failed,
    bytes,
    stopReason,
  ];
  @override
  String get aliasedName => _alias ?? actualTableName;
  @override
  String get actualTableName => $name;
  static const String $name = 'run';
  @override
  VerificationContext validateIntegrity(
    Insertable<RunRow> instance, {
    bool isInserting = false,
  }) {
    final context = VerificationContext();
    final data = instance.toColumns(true);
    if (data.containsKey('id')) {
      context.handle(_idMeta, id.isAcceptableOrUnknown(data['id']!, _idMeta));
    }
    if (data.containsKey('started_at')) {
      context.handle(
        _startedAtMeta,
        startedAt.isAcceptableOrUnknown(data['started_at']!, _startedAtMeta),
      );
    }
    if (data.containsKey('ended_at')) {
      context.handle(
        _endedAtMeta,
        endedAt.isAcceptableOrUnknown(data['ended_at']!, _endedAtMeta),
      );
    }
    if (data.containsKey('trigger')) {
      context.handle(
        _triggerMeta,
        trigger.isAcceptableOrUnknown(data['trigger']!, _triggerMeta),
      );
    }
    if (data.containsKey('uploaded')) {
      context.handle(
        _uploadedMeta,
        uploaded.isAcceptableOrUnknown(data['uploaded']!, _uploadedMeta),
      );
    }
    if (data.containsKey('skipped')) {
      context.handle(
        _skippedMeta,
        skipped.isAcceptableOrUnknown(data['skipped']!, _skippedMeta),
      );
    }
    if (data.containsKey('failed')) {
      context.handle(
        _failedMeta,
        failed.isAcceptableOrUnknown(data['failed']!, _failedMeta),
      );
    }
    if (data.containsKey('bytes')) {
      context.handle(
        _bytesMeta,
        bytes.isAcceptableOrUnknown(data['bytes']!, _bytesMeta),
      );
    }
    if (data.containsKey('stop_reason')) {
      context.handle(
        _stopReasonMeta,
        stopReason.isAcceptableOrUnknown(data['stop_reason']!, _stopReasonMeta),
      );
    }
    return context;
  }

  @override
  Set<GeneratedColumn> get $primaryKey => {id};
  @override
  RunRow map(Map<String, dynamic> data, {String? tablePrefix}) {
    final effectivePrefix = tablePrefix != null ? '$tablePrefix.' : '';
    return RunRow(
      id: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}id'],
      )!,
      startedAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}started_at'],
      ),
      endedAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}ended_at'],
      ),
      trigger: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}trigger'],
      ),
      uploaded: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}uploaded'],
      ),
      skipped: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}skipped'],
      ),
      failed: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}failed'],
      ),
      bytes: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}bytes'],
      ),
      stopReason: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}stop_reason'],
      ),
    );
  }

  @override
  $RunsTable createAlias(String alias) {
    return $RunsTable(attachedDatabase, alias);
  }
}

class RunRow extends DataClass implements Insertable<RunRow> {
  /// The run's id.
  final int id;

  /// When the run started.
  final int? startedAt;

  /// When the run ended; empty while it runs.
  final int? endedAt;

  /// What started the run (scheduled, new media, user).
  final String? trigger;

  /// Resources uploaded in the run.
  final int? uploaded;

  /// Resources skipped in the run.
  final int? skipped;

  /// Resources that failed in the run.
  final int? failed;

  /// Bytes sent in the run.
  final int? bytes;

  /// Why the run ended early, if it did.
  final String? stopReason;
  const RunRow({
    required this.id,
    this.startedAt,
    this.endedAt,
    this.trigger,
    this.uploaded,
    this.skipped,
    this.failed,
    this.bytes,
    this.stopReason,
  });
  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    map['id'] = Variable<int>(id);
    if (!nullToAbsent || startedAt != null) {
      map['started_at'] = Variable<int>(startedAt);
    }
    if (!nullToAbsent || endedAt != null) {
      map['ended_at'] = Variable<int>(endedAt);
    }
    if (!nullToAbsent || trigger != null) {
      map['trigger'] = Variable<String>(trigger);
    }
    if (!nullToAbsent || uploaded != null) {
      map['uploaded'] = Variable<int>(uploaded);
    }
    if (!nullToAbsent || skipped != null) {
      map['skipped'] = Variable<int>(skipped);
    }
    if (!nullToAbsent || failed != null) {
      map['failed'] = Variable<int>(failed);
    }
    if (!nullToAbsent || bytes != null) {
      map['bytes'] = Variable<int>(bytes);
    }
    if (!nullToAbsent || stopReason != null) {
      map['stop_reason'] = Variable<String>(stopReason);
    }
    return map;
  }

  RunsCompanion toCompanion(bool nullToAbsent) {
    return RunsCompanion(
      id: Value(id),
      startedAt: startedAt == null && nullToAbsent
          ? const Value.absent()
          : Value(startedAt),
      endedAt: endedAt == null && nullToAbsent
          ? const Value.absent()
          : Value(endedAt),
      trigger: trigger == null && nullToAbsent
          ? const Value.absent()
          : Value(trigger),
      uploaded: uploaded == null && nullToAbsent
          ? const Value.absent()
          : Value(uploaded),
      skipped: skipped == null && nullToAbsent
          ? const Value.absent()
          : Value(skipped),
      failed: failed == null && nullToAbsent
          ? const Value.absent()
          : Value(failed),
      bytes: bytes == null && nullToAbsent
          ? const Value.absent()
          : Value(bytes),
      stopReason: stopReason == null && nullToAbsent
          ? const Value.absent()
          : Value(stopReason),
    );
  }

  factory RunRow.fromJson(
    Map<String, dynamic> json, {
    ValueSerializer? serializer,
  }) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return RunRow(
      id: serializer.fromJson<int>(json['id']),
      startedAt: serializer.fromJson<int?>(json['startedAt']),
      endedAt: serializer.fromJson<int?>(json['endedAt']),
      trigger: serializer.fromJson<String?>(json['trigger']),
      uploaded: serializer.fromJson<int?>(json['uploaded']),
      skipped: serializer.fromJson<int?>(json['skipped']),
      failed: serializer.fromJson<int?>(json['failed']),
      bytes: serializer.fromJson<int?>(json['bytes']),
      stopReason: serializer.fromJson<String?>(json['stopReason']),
    );
  }
  @override
  Map<String, dynamic> toJson({ValueSerializer? serializer}) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return <String, dynamic>{
      'id': serializer.toJson<int>(id),
      'startedAt': serializer.toJson<int?>(startedAt),
      'endedAt': serializer.toJson<int?>(endedAt),
      'trigger': serializer.toJson<String?>(trigger),
      'uploaded': serializer.toJson<int?>(uploaded),
      'skipped': serializer.toJson<int?>(skipped),
      'failed': serializer.toJson<int?>(failed),
      'bytes': serializer.toJson<int?>(bytes),
      'stopReason': serializer.toJson<String?>(stopReason),
    };
  }

  RunRow copyWith({
    int? id,
    Value<int?> startedAt = const Value.absent(),
    Value<int?> endedAt = const Value.absent(),
    Value<String?> trigger = const Value.absent(),
    Value<int?> uploaded = const Value.absent(),
    Value<int?> skipped = const Value.absent(),
    Value<int?> failed = const Value.absent(),
    Value<int?> bytes = const Value.absent(),
    Value<String?> stopReason = const Value.absent(),
  }) => RunRow(
    id: id ?? this.id,
    startedAt: startedAt.present ? startedAt.value : this.startedAt,
    endedAt: endedAt.present ? endedAt.value : this.endedAt,
    trigger: trigger.present ? trigger.value : this.trigger,
    uploaded: uploaded.present ? uploaded.value : this.uploaded,
    skipped: skipped.present ? skipped.value : this.skipped,
    failed: failed.present ? failed.value : this.failed,
    bytes: bytes.present ? bytes.value : this.bytes,
    stopReason: stopReason.present ? stopReason.value : this.stopReason,
  );
  RunRow copyWithCompanion(RunsCompanion data) {
    return RunRow(
      id: data.id.present ? data.id.value : this.id,
      startedAt: data.startedAt.present ? data.startedAt.value : this.startedAt,
      endedAt: data.endedAt.present ? data.endedAt.value : this.endedAt,
      trigger: data.trigger.present ? data.trigger.value : this.trigger,
      uploaded: data.uploaded.present ? data.uploaded.value : this.uploaded,
      skipped: data.skipped.present ? data.skipped.value : this.skipped,
      failed: data.failed.present ? data.failed.value : this.failed,
      bytes: data.bytes.present ? data.bytes.value : this.bytes,
      stopReason: data.stopReason.present
          ? data.stopReason.value
          : this.stopReason,
    );
  }

  @override
  String toString() {
    return (StringBuffer('RunRow(')
          ..write('id: $id, ')
          ..write('startedAt: $startedAt, ')
          ..write('endedAt: $endedAt, ')
          ..write('trigger: $trigger, ')
          ..write('uploaded: $uploaded, ')
          ..write('skipped: $skipped, ')
          ..write('failed: $failed, ')
          ..write('bytes: $bytes, ')
          ..write('stopReason: $stopReason')
          ..write(')'))
        .toString();
  }

  @override
  int get hashCode => Object.hash(
    id,
    startedAt,
    endedAt,
    trigger,
    uploaded,
    skipped,
    failed,
    bytes,
    stopReason,
  );
  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      (other is RunRow &&
          other.id == this.id &&
          other.startedAt == this.startedAt &&
          other.endedAt == this.endedAt &&
          other.trigger == this.trigger &&
          other.uploaded == this.uploaded &&
          other.skipped == this.skipped &&
          other.failed == this.failed &&
          other.bytes == this.bytes &&
          other.stopReason == this.stopReason);
}

class RunsCompanion extends UpdateCompanion<RunRow> {
  final Value<int> id;
  final Value<int?> startedAt;
  final Value<int?> endedAt;
  final Value<String?> trigger;
  final Value<int?> uploaded;
  final Value<int?> skipped;
  final Value<int?> failed;
  final Value<int?> bytes;
  final Value<String?> stopReason;
  const RunsCompanion({
    this.id = const Value.absent(),
    this.startedAt = const Value.absent(),
    this.endedAt = const Value.absent(),
    this.trigger = const Value.absent(),
    this.uploaded = const Value.absent(),
    this.skipped = const Value.absent(),
    this.failed = const Value.absent(),
    this.bytes = const Value.absent(),
    this.stopReason = const Value.absent(),
  });
  RunsCompanion.insert({
    this.id = const Value.absent(),
    this.startedAt = const Value.absent(),
    this.endedAt = const Value.absent(),
    this.trigger = const Value.absent(),
    this.uploaded = const Value.absent(),
    this.skipped = const Value.absent(),
    this.failed = const Value.absent(),
    this.bytes = const Value.absent(),
    this.stopReason = const Value.absent(),
  });
  static Insertable<RunRow> custom({
    Expression<int>? id,
    Expression<int>? startedAt,
    Expression<int>? endedAt,
    Expression<String>? trigger,
    Expression<int>? uploaded,
    Expression<int>? skipped,
    Expression<int>? failed,
    Expression<int>? bytes,
    Expression<String>? stopReason,
  }) {
    return RawValuesInsertable({
      if (id != null) 'id': id,
      if (startedAt != null) 'started_at': startedAt,
      if (endedAt != null) 'ended_at': endedAt,
      if (trigger != null) 'trigger': trigger,
      if (uploaded != null) 'uploaded': uploaded,
      if (skipped != null) 'skipped': skipped,
      if (failed != null) 'failed': failed,
      if (bytes != null) 'bytes': bytes,
      if (stopReason != null) 'stop_reason': stopReason,
    });
  }

  RunsCompanion copyWith({
    Value<int>? id,
    Value<int?>? startedAt,
    Value<int?>? endedAt,
    Value<String?>? trigger,
    Value<int?>? uploaded,
    Value<int?>? skipped,
    Value<int?>? failed,
    Value<int?>? bytes,
    Value<String?>? stopReason,
  }) {
    return RunsCompanion(
      id: id ?? this.id,
      startedAt: startedAt ?? this.startedAt,
      endedAt: endedAt ?? this.endedAt,
      trigger: trigger ?? this.trigger,
      uploaded: uploaded ?? this.uploaded,
      skipped: skipped ?? this.skipped,
      failed: failed ?? this.failed,
      bytes: bytes ?? this.bytes,
      stopReason: stopReason ?? this.stopReason,
    );
  }

  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    if (id.present) {
      map['id'] = Variable<int>(id.value);
    }
    if (startedAt.present) {
      map['started_at'] = Variable<int>(startedAt.value);
    }
    if (endedAt.present) {
      map['ended_at'] = Variable<int>(endedAt.value);
    }
    if (trigger.present) {
      map['trigger'] = Variable<String>(trigger.value);
    }
    if (uploaded.present) {
      map['uploaded'] = Variable<int>(uploaded.value);
    }
    if (skipped.present) {
      map['skipped'] = Variable<int>(skipped.value);
    }
    if (failed.present) {
      map['failed'] = Variable<int>(failed.value);
    }
    if (bytes.present) {
      map['bytes'] = Variable<int>(bytes.value);
    }
    if (stopReason.present) {
      map['stop_reason'] = Variable<String>(stopReason.value);
    }
    return map;
  }

  @override
  String toString() {
    return (StringBuffer('RunsCompanion(')
          ..write('id: $id, ')
          ..write('startedAt: $startedAt, ')
          ..write('endedAt: $endedAt, ')
          ..write('trigger: $trigger, ')
          ..write('uploaded: $uploaded, ')
          ..write('skipped: $skipped, ')
          ..write('failed: $failed, ')
          ..write('bytes: $bytes, ')
          ..write('stopReason: $stopReason')
          ..write(')'))
        .toString();
  }
}

abstract class _$LedgerDatabase extends GeneratedDatabase {
  _$LedgerDatabase(QueryExecutor e) : super(e);
  $LedgerDatabaseManager get managers => $LedgerDatabaseManager(this);
  late final $DevicesTable devices = $DevicesTable(this);
  late final $AssetsTable assets = $AssetsTable(this);
  late final $RunsTable runs = $RunsTable(this);
  @override
  Iterable<TableInfo<Table, Object?>> get allTables =>
      allSchemaEntities.whereType<TableInfo<Table, Object?>>();
  @override
  List<DatabaseSchemaEntity> get allSchemaEntities => [devices, assets, runs];
}

typedef $$DevicesTableCreateCompanionBuilder = DevicesCompanion Function({
  required String id,
  required String server,
  required String account,
  required String household,
  required String name,
  Value<String?> rootFolderId,
  required int createdAt,
  Value<String?> storageScope,
  Value<int?> storageRecheckAt,
  Value<int> rowid,
});
typedef $$DevicesTableUpdateCompanionBuilder = DevicesCompanion Function({
  Value<String> id,
  Value<String> server,
  Value<String> account,
  Value<String> household,
  Value<String> name,
  Value<String?> rootFolderId,
  Value<int> createdAt,
  Value<String?> storageScope,
  Value<int?> storageRecheckAt,
  Value<int> rowid,
});

class $$DevicesTableFilterComposer
    extends Composer<_$LedgerDatabase, $DevicesTable> {
  $$DevicesTableFilterComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  ColumnFilters<String> get id => $composableBuilder(
    column: $table.id,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get server => $composableBuilder(
    column: $table.server,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get account => $composableBuilder(
    column: $table.account,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get household => $composableBuilder(
    column: $table.household,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get name => $composableBuilder(
    column: $table.name,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get rootFolderId => $composableBuilder(
    column: $table.rootFolderId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get createdAt => $composableBuilder(
    column: $table.createdAt,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get storageScope => $composableBuilder(
    column: $table.storageScope,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get storageRecheckAt => $composableBuilder(
    column: $table.storageRecheckAt,
    builder: (column) => ColumnFilters(column),
  );
}

class $$DevicesTableOrderingComposer
    extends Composer<_$LedgerDatabase, $DevicesTable> {
  $$DevicesTableOrderingComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  ColumnOrderings<String> get id => $composableBuilder(
    column: $table.id,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get server => $composableBuilder(
    column: $table.server,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get account => $composableBuilder(
    column: $table.account,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get household => $composableBuilder(
    column: $table.household,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get name => $composableBuilder(
    column: $table.name,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get rootFolderId => $composableBuilder(
    column: $table.rootFolderId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get createdAt => $composableBuilder(
    column: $table.createdAt,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get storageScope => $composableBuilder(
    column: $table.storageScope,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get storageRecheckAt => $composableBuilder(
    column: $table.storageRecheckAt,
    builder: (column) => ColumnOrderings(column),
  );
}

class $$DevicesTableAnnotationComposer
    extends Composer<_$LedgerDatabase, $DevicesTable> {
  $$DevicesTableAnnotationComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  GeneratedColumn<String> get id =>
      $composableBuilder(column: $table.id, builder: (column) => column);

  GeneratedColumn<String> get server =>
      $composableBuilder(column: $table.server, builder: (column) => column);

  GeneratedColumn<String> get account =>
      $composableBuilder(column: $table.account, builder: (column) => column);

  GeneratedColumn<String> get household =>
      $composableBuilder(column: $table.household, builder: (column) => column);

  GeneratedColumn<String> get name =>
      $composableBuilder(column: $table.name, builder: (column) => column);

  GeneratedColumn<String> get rootFolderId => $composableBuilder(
    column: $table.rootFolderId,
    builder: (column) => column,
  );

  GeneratedColumn<int> get createdAt =>
      $composableBuilder(column: $table.createdAt, builder: (column) => column);

  GeneratedColumn<String> get storageScope => $composableBuilder(
    column: $table.storageScope,
    builder: (column) => column,
  );

  GeneratedColumn<int> get storageRecheckAt => $composableBuilder(
    column: $table.storageRecheckAt,
    builder: (column) => column,
  );
}

class $$DevicesTableTableManager
    extends
        RootTableManager<
          _$LedgerDatabase,
          $DevicesTable,
          DeviceRow,
          $$DevicesTableFilterComposer,
          $$DevicesTableOrderingComposer,
          $$DevicesTableAnnotationComposer,
          $$DevicesTableCreateCompanionBuilder,
          $$DevicesTableUpdateCompanionBuilder,
          (
            DeviceRow,
            BaseReferences<_$LedgerDatabase, $DevicesTable, DeviceRow>,
          ),
          DeviceRow,
          PrefetchHooks Function()
        > {
  $$DevicesTableTableManager(_$LedgerDatabase db, $DevicesTable table)
    : super(
        TableManagerState(
          db: db,
          table: table,
          createFilteringComposer: () =>
              $$DevicesTableFilterComposer($db: db, $table: table),
          createOrderingComposer: () =>
              $$DevicesTableOrderingComposer($db: db, $table: table),
          createComputedFieldComposer: () =>
              $$DevicesTableAnnotationComposer($db: db, $table: table),
          updateCompanionCallback:
              ({
                Value<String> id = const Value.absent(),
                Value<String> server = const Value.absent(),
                Value<String> account = const Value.absent(),
                Value<String> household = const Value.absent(),
                Value<String> name = const Value.absent(),
                Value<String?> rootFolderId = const Value.absent(),
                Value<int> createdAt = const Value.absent(),
                Value<String?> storageScope = const Value.absent(),
                Value<int?> storageRecheckAt = const Value.absent(),
                Value<int> rowid = const Value.absent(),
              }) => DevicesCompanion(
                id: id,
                server: server,
                account: account,
                household: household,
                name: name,
                rootFolderId: rootFolderId,
                createdAt: createdAt,
                storageScope: storageScope,
                storageRecheckAt: storageRecheckAt,
                rowid: rowid,
              ),
          createCompanionCallback:
              ({
                required String id,
                required String server,
                required String account,
                required String household,
                required String name,
                Value<String?> rootFolderId = const Value.absent(),
                required int createdAt,
                Value<String?> storageScope = const Value.absent(),
                Value<int?> storageRecheckAt = const Value.absent(),
                Value<int> rowid = const Value.absent(),
              }) => DevicesCompanion.insert(
                id: id,
                server: server,
                account: account,
                household: household,
                name: name,
                rootFolderId: rootFolderId,
                createdAt: createdAt,
                storageScope: storageScope,
                storageRecheckAt: storageRecheckAt,
                rowid: rowid,
              ),
          withReferenceMapper: (p0) => p0
              .map(
                (e) => (
                  e.readTable<$DevicesTable, DeviceRow>(table),
                  BaseReferences<_$LedgerDatabase, $DevicesTable, DeviceRow>(
                    db,
                    table,
                    e,
                  ),
                ),
              )
              .toList(),
          prefetchHooksCallback: null,
        ),
      );
}

typedef $$DevicesTableProcessedTableManager =
    ProcessedTableManager<
      _$LedgerDatabase,
      $DevicesTable,
      DeviceRow,
      $$DevicesTableFilterComposer,
      $$DevicesTableOrderingComposer,
      $$DevicesTableAnnotationComposer,
      $$DevicesTableCreateCompanionBuilder,
      $$DevicesTableUpdateCompanionBuilder,
      (DeviceRow, BaseReferences<_$LedgerDatabase, $DevicesTable, DeviceRow>),
      DeviceRow,
      PrefetchHooks Function()
    >;
typedef $$AssetsTableCreateCompanionBuilder = AssetsCompanion Function({
  required String localId,
  required String resource,
  required String deviceId,
  required int modifiedAt,
  Value<int?> size,
  Value<String?> blake3,
  required String status,
  Value<int> attempts,
  Value<String?> lastProblem,
  Value<String?> uploadUrl,
  Value<String?> idemKey,
  Value<String?> uploadBlake3,
  Value<int?> uploadSize,
  Value<String?> fileId,
  Value<String?> fileName,
  Value<String?> fileBlake3,
  Value<int?> fileSize,
  Value<int?> takenAt,
  Value<int?> retryNotBefore,
  Value<String?> sharedAlbumIds,
  Value<bool?> originalOnly,
  Value<int> rowid,
});
typedef $$AssetsTableUpdateCompanionBuilder = AssetsCompanion Function({
  Value<String> localId,
  Value<String> resource,
  Value<String> deviceId,
  Value<int> modifiedAt,
  Value<int?> size,
  Value<String?> blake3,
  Value<String> status,
  Value<int> attempts,
  Value<String?> lastProblem,
  Value<String?> uploadUrl,
  Value<String?> idemKey,
  Value<String?> uploadBlake3,
  Value<int?> uploadSize,
  Value<String?> fileId,
  Value<String?> fileName,
  Value<String?> fileBlake3,
  Value<int?> fileSize,
  Value<int?> takenAt,
  Value<int?> retryNotBefore,
  Value<String?> sharedAlbumIds,
  Value<bool?> originalOnly,
  Value<int> rowid,
});

class $$AssetsTableFilterComposer
    extends Composer<_$LedgerDatabase, $AssetsTable> {
  $$AssetsTableFilterComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  ColumnFilters<String> get localId => $composableBuilder(
    column: $table.localId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get resource => $composableBuilder(
    column: $table.resource,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get deviceId => $composableBuilder(
    column: $table.deviceId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get modifiedAt => $composableBuilder(
    column: $table.modifiedAt,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get size => $composableBuilder(
    column: $table.size,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get blake3 => $composableBuilder(
    column: $table.blake3,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get status => $composableBuilder(
    column: $table.status,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get attempts => $composableBuilder(
    column: $table.attempts,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get lastProblem => $composableBuilder(
    column: $table.lastProblem,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get uploadUrl => $composableBuilder(
    column: $table.uploadUrl,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get idemKey => $composableBuilder(
    column: $table.idemKey,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get uploadBlake3 => $composableBuilder(
    column: $table.uploadBlake3,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get uploadSize => $composableBuilder(
    column: $table.uploadSize,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get fileId => $composableBuilder(
    column: $table.fileId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get fileName => $composableBuilder(
    column: $table.fileName,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get fileBlake3 => $composableBuilder(
    column: $table.fileBlake3,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get fileSize => $composableBuilder(
    column: $table.fileSize,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get takenAt => $composableBuilder(
    column: $table.takenAt,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get retryNotBefore => $composableBuilder(
    column: $table.retryNotBefore,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get sharedAlbumIds => $composableBuilder(
    column: $table.sharedAlbumIds,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<bool> get originalOnly => $composableBuilder(
    column: $table.originalOnly,
    builder: (column) => ColumnFilters(column),
  );
}

class $$AssetsTableOrderingComposer
    extends Composer<_$LedgerDatabase, $AssetsTable> {
  $$AssetsTableOrderingComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  ColumnOrderings<String> get localId => $composableBuilder(
    column: $table.localId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get resource => $composableBuilder(
    column: $table.resource,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get deviceId => $composableBuilder(
    column: $table.deviceId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get modifiedAt => $composableBuilder(
    column: $table.modifiedAt,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get size => $composableBuilder(
    column: $table.size,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get blake3 => $composableBuilder(
    column: $table.blake3,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get status => $composableBuilder(
    column: $table.status,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get attempts => $composableBuilder(
    column: $table.attempts,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get lastProblem => $composableBuilder(
    column: $table.lastProblem,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get uploadUrl => $composableBuilder(
    column: $table.uploadUrl,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get idemKey => $composableBuilder(
    column: $table.idemKey,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get uploadBlake3 => $composableBuilder(
    column: $table.uploadBlake3,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get uploadSize => $composableBuilder(
    column: $table.uploadSize,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get fileId => $composableBuilder(
    column: $table.fileId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get fileName => $composableBuilder(
    column: $table.fileName,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get fileBlake3 => $composableBuilder(
    column: $table.fileBlake3,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get fileSize => $composableBuilder(
    column: $table.fileSize,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get takenAt => $composableBuilder(
    column: $table.takenAt,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get retryNotBefore => $composableBuilder(
    column: $table.retryNotBefore,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get sharedAlbumIds => $composableBuilder(
    column: $table.sharedAlbumIds,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<bool> get originalOnly => $composableBuilder(
    column: $table.originalOnly,
    builder: (column) => ColumnOrderings(column),
  );
}

class $$AssetsTableAnnotationComposer
    extends Composer<_$LedgerDatabase, $AssetsTable> {
  $$AssetsTableAnnotationComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  GeneratedColumn<String> get localId =>
      $composableBuilder(column: $table.localId, builder: (column) => column);

  GeneratedColumn<String> get resource =>
      $composableBuilder(column: $table.resource, builder: (column) => column);

  GeneratedColumn<String> get deviceId =>
      $composableBuilder(column: $table.deviceId, builder: (column) => column);

  GeneratedColumn<int> get modifiedAt => $composableBuilder(
    column: $table.modifiedAt,
    builder: (column) => column,
  );

  GeneratedColumn<int> get size =>
      $composableBuilder(column: $table.size, builder: (column) => column);

  GeneratedColumn<String> get blake3 =>
      $composableBuilder(column: $table.blake3, builder: (column) => column);

  GeneratedColumn<String> get status =>
      $composableBuilder(column: $table.status, builder: (column) => column);

  GeneratedColumn<int> get attempts =>
      $composableBuilder(column: $table.attempts, builder: (column) => column);

  GeneratedColumn<String> get lastProblem => $composableBuilder(
    column: $table.lastProblem,
    builder: (column) => column,
  );

  GeneratedColumn<String> get uploadUrl =>
      $composableBuilder(column: $table.uploadUrl, builder: (column) => column);

  GeneratedColumn<String> get idemKey =>
      $composableBuilder(column: $table.idemKey, builder: (column) => column);

  GeneratedColumn<String> get uploadBlake3 => $composableBuilder(
    column: $table.uploadBlake3,
    builder: (column) => column,
  );

  GeneratedColumn<int> get uploadSize => $composableBuilder(
    column: $table.uploadSize,
    builder: (column) => column,
  );

  GeneratedColumn<String> get fileId =>
      $composableBuilder(column: $table.fileId, builder: (column) => column);

  GeneratedColumn<String> get fileName =>
      $composableBuilder(column: $table.fileName, builder: (column) => column);

  GeneratedColumn<String> get fileBlake3 => $composableBuilder(
    column: $table.fileBlake3,
    builder: (column) => column,
  );

  GeneratedColumn<int> get fileSize =>
      $composableBuilder(column: $table.fileSize, builder: (column) => column);

  GeneratedColumn<int> get takenAt =>
      $composableBuilder(column: $table.takenAt, builder: (column) => column);

  GeneratedColumn<int> get retryNotBefore => $composableBuilder(
    column: $table.retryNotBefore,
    builder: (column) => column,
  );

  GeneratedColumn<String> get sharedAlbumIds => $composableBuilder(
    column: $table.sharedAlbumIds,
    builder: (column) => column,
  );

  GeneratedColumn<bool> get originalOnly => $composableBuilder(
    column: $table.originalOnly,
    builder: (column) => column,
  );
}

class $$AssetsTableTableManager
    extends
        RootTableManager<
          _$LedgerDatabase,
          $AssetsTable,
          AssetRow,
          $$AssetsTableFilterComposer,
          $$AssetsTableOrderingComposer,
          $$AssetsTableAnnotationComposer,
          $$AssetsTableCreateCompanionBuilder,
          $$AssetsTableUpdateCompanionBuilder,
          (AssetRow, BaseReferences<_$LedgerDatabase, $AssetsTable, AssetRow>),
          AssetRow,
          PrefetchHooks Function()
        > {
  $$AssetsTableTableManager(_$LedgerDatabase db, $AssetsTable table)
    : super(
        TableManagerState(
          db: db,
          table: table,
          createFilteringComposer: () =>
              $$AssetsTableFilterComposer($db: db, $table: table),
          createOrderingComposer: () =>
              $$AssetsTableOrderingComposer($db: db, $table: table),
          createComputedFieldComposer: () =>
              $$AssetsTableAnnotationComposer($db: db, $table: table),
          updateCompanionCallback:
              ({
                Value<String> localId = const Value.absent(),
                Value<String> resource = const Value.absent(),
                Value<String> deviceId = const Value.absent(),
                Value<int> modifiedAt = const Value.absent(),
                Value<int?> size = const Value.absent(),
                Value<String?> blake3 = const Value.absent(),
                Value<String> status = const Value.absent(),
                Value<int> attempts = const Value.absent(),
                Value<String?> lastProblem = const Value.absent(),
                Value<String?> uploadUrl = const Value.absent(),
                Value<String?> idemKey = const Value.absent(),
                Value<String?> uploadBlake3 = const Value.absent(),
                Value<int?> uploadSize = const Value.absent(),
                Value<String?> fileId = const Value.absent(),
                Value<String?> fileName = const Value.absent(),
                Value<String?> fileBlake3 = const Value.absent(),
                Value<int?> fileSize = const Value.absent(),
                Value<int?> takenAt = const Value.absent(),
                Value<int?> retryNotBefore = const Value.absent(),
                Value<String?> sharedAlbumIds = const Value.absent(),
                Value<bool?> originalOnly = const Value.absent(),
                Value<int> rowid = const Value.absent(),
              }) => AssetsCompanion(
                localId: localId,
                resource: resource,
                deviceId: deviceId,
                modifiedAt: modifiedAt,
                size: size,
                blake3: blake3,
                status: status,
                attempts: attempts,
                lastProblem: lastProblem,
                uploadUrl: uploadUrl,
                idemKey: idemKey,
                uploadBlake3: uploadBlake3,
                uploadSize: uploadSize,
                fileId: fileId,
                fileName: fileName,
                fileBlake3: fileBlake3,
                fileSize: fileSize,
                takenAt: takenAt,
                retryNotBefore: retryNotBefore,
                sharedAlbumIds: sharedAlbumIds,
                originalOnly: originalOnly,
                rowid: rowid,
              ),
          createCompanionCallback:
              ({
                required String localId,
                required String resource,
                required String deviceId,
                required int modifiedAt,
                Value<int?> size = const Value.absent(),
                Value<String?> blake3 = const Value.absent(),
                required String status,
                Value<int> attempts = const Value.absent(),
                Value<String?> lastProblem = const Value.absent(),
                Value<String?> uploadUrl = const Value.absent(),
                Value<String?> idemKey = const Value.absent(),
                Value<String?> uploadBlake3 = const Value.absent(),
                Value<int?> uploadSize = const Value.absent(),
                Value<String?> fileId = const Value.absent(),
                Value<String?> fileName = const Value.absent(),
                Value<String?> fileBlake3 = const Value.absent(),
                Value<int?> fileSize = const Value.absent(),
                Value<int?> takenAt = const Value.absent(),
                Value<int?> retryNotBefore = const Value.absent(),
                Value<String?> sharedAlbumIds = const Value.absent(),
                Value<bool?> originalOnly = const Value.absent(),
                Value<int> rowid = const Value.absent(),
              }) => AssetsCompanion.insert(
                localId: localId,
                resource: resource,
                deviceId: deviceId,
                modifiedAt: modifiedAt,
                size: size,
                blake3: blake3,
                status: status,
                attempts: attempts,
                lastProblem: lastProblem,
                uploadUrl: uploadUrl,
                idemKey: idemKey,
                uploadBlake3: uploadBlake3,
                uploadSize: uploadSize,
                fileId: fileId,
                fileName: fileName,
                fileBlake3: fileBlake3,
                fileSize: fileSize,
                takenAt: takenAt,
                retryNotBefore: retryNotBefore,
                sharedAlbumIds: sharedAlbumIds,
                originalOnly: originalOnly,
                rowid: rowid,
              ),
          withReferenceMapper: (p0) => p0
              .map(
                (e) => (
                  e.readTable<$AssetsTable, AssetRow>(table),
                  BaseReferences<_$LedgerDatabase, $AssetsTable, AssetRow>(
                    db,
                    table,
                    e,
                  ),
                ),
              )
              .toList(),
          prefetchHooksCallback: null,
        ),
      );
}

typedef $$AssetsTableProcessedTableManager =
    ProcessedTableManager<
      _$LedgerDatabase,
      $AssetsTable,
      AssetRow,
      $$AssetsTableFilterComposer,
      $$AssetsTableOrderingComposer,
      $$AssetsTableAnnotationComposer,
      $$AssetsTableCreateCompanionBuilder,
      $$AssetsTableUpdateCompanionBuilder,
      (AssetRow, BaseReferences<_$LedgerDatabase, $AssetsTable, AssetRow>),
      AssetRow,
      PrefetchHooks Function()
    >;
typedef $$RunsTableCreateCompanionBuilder = RunsCompanion Function({
  Value<int> id,
  Value<int?> startedAt,
  Value<int?> endedAt,
  Value<String?> trigger,
  Value<int?> uploaded,
  Value<int?> skipped,
  Value<int?> failed,
  Value<int?> bytes,
  Value<String?> stopReason,
});
typedef $$RunsTableUpdateCompanionBuilder = RunsCompanion Function({
  Value<int> id,
  Value<int?> startedAt,
  Value<int?> endedAt,
  Value<String?> trigger,
  Value<int?> uploaded,
  Value<int?> skipped,
  Value<int?> failed,
  Value<int?> bytes,
  Value<String?> stopReason,
});

class $$RunsTableFilterComposer extends Composer<_$LedgerDatabase, $RunsTable> {
  $$RunsTableFilterComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  ColumnFilters<int> get id => $composableBuilder(
    column: $table.id,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get startedAt => $composableBuilder(
    column: $table.startedAt,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get endedAt => $composableBuilder(
    column: $table.endedAt,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get trigger => $composableBuilder(
    column: $table.trigger,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get uploaded => $composableBuilder(
    column: $table.uploaded,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get skipped => $composableBuilder(
    column: $table.skipped,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get failed => $composableBuilder(
    column: $table.failed,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get bytes => $composableBuilder(
    column: $table.bytes,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get stopReason => $composableBuilder(
    column: $table.stopReason,
    builder: (column) => ColumnFilters(column),
  );
}

class $$RunsTableOrderingComposer
    extends Composer<_$LedgerDatabase, $RunsTable> {
  $$RunsTableOrderingComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  ColumnOrderings<int> get id => $composableBuilder(
    column: $table.id,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get startedAt => $composableBuilder(
    column: $table.startedAt,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get endedAt => $composableBuilder(
    column: $table.endedAt,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get trigger => $composableBuilder(
    column: $table.trigger,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get uploaded => $composableBuilder(
    column: $table.uploaded,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get skipped => $composableBuilder(
    column: $table.skipped,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get failed => $composableBuilder(
    column: $table.failed,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get bytes => $composableBuilder(
    column: $table.bytes,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get stopReason => $composableBuilder(
    column: $table.stopReason,
    builder: (column) => ColumnOrderings(column),
  );
}

class $$RunsTableAnnotationComposer
    extends Composer<_$LedgerDatabase, $RunsTable> {
  $$RunsTableAnnotationComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  GeneratedColumn<int> get id =>
      $composableBuilder(column: $table.id, builder: (column) => column);

  GeneratedColumn<int> get startedAt =>
      $composableBuilder(column: $table.startedAt, builder: (column) => column);

  GeneratedColumn<int> get endedAt =>
      $composableBuilder(column: $table.endedAt, builder: (column) => column);

  GeneratedColumn<String> get trigger =>
      $composableBuilder(column: $table.trigger, builder: (column) => column);

  GeneratedColumn<int> get uploaded =>
      $composableBuilder(column: $table.uploaded, builder: (column) => column);

  GeneratedColumn<int> get skipped =>
      $composableBuilder(column: $table.skipped, builder: (column) => column);

  GeneratedColumn<int> get failed =>
      $composableBuilder(column: $table.failed, builder: (column) => column);

  GeneratedColumn<int> get bytes =>
      $composableBuilder(column: $table.bytes, builder: (column) => column);

  GeneratedColumn<String> get stopReason => $composableBuilder(
    column: $table.stopReason,
    builder: (column) => column,
  );
}

class $$RunsTableTableManager
    extends
        RootTableManager<
          _$LedgerDatabase,
          $RunsTable,
          RunRow,
          $$RunsTableFilterComposer,
          $$RunsTableOrderingComposer,
          $$RunsTableAnnotationComposer,
          $$RunsTableCreateCompanionBuilder,
          $$RunsTableUpdateCompanionBuilder,
          (RunRow, BaseReferences<_$LedgerDatabase, $RunsTable, RunRow>),
          RunRow,
          PrefetchHooks Function()
        > {
  $$RunsTableTableManager(_$LedgerDatabase db, $RunsTable table)
    : super(
        TableManagerState(
          db: db,
          table: table,
          createFilteringComposer: () =>
              $$RunsTableFilterComposer($db: db, $table: table),
          createOrderingComposer: () =>
              $$RunsTableOrderingComposer($db: db, $table: table),
          createComputedFieldComposer: () =>
              $$RunsTableAnnotationComposer($db: db, $table: table),
          updateCompanionCallback:
              ({
                Value<int> id = const Value.absent(),
                Value<int?> startedAt = const Value.absent(),
                Value<int?> endedAt = const Value.absent(),
                Value<String?> trigger = const Value.absent(),
                Value<int?> uploaded = const Value.absent(),
                Value<int?> skipped = const Value.absent(),
                Value<int?> failed = const Value.absent(),
                Value<int?> bytes = const Value.absent(),
                Value<String?> stopReason = const Value.absent(),
              }) => RunsCompanion(
                id: id,
                startedAt: startedAt,
                endedAt: endedAt,
                trigger: trigger,
                uploaded: uploaded,
                skipped: skipped,
                failed: failed,
                bytes: bytes,
                stopReason: stopReason,
              ),
          createCompanionCallback:
              ({
                Value<int> id = const Value.absent(),
                Value<int?> startedAt = const Value.absent(),
                Value<int?> endedAt = const Value.absent(),
                Value<String?> trigger = const Value.absent(),
                Value<int?> uploaded = const Value.absent(),
                Value<int?> skipped = const Value.absent(),
                Value<int?> failed = const Value.absent(),
                Value<int?> bytes = const Value.absent(),
                Value<String?> stopReason = const Value.absent(),
              }) => RunsCompanion.insert(
                id: id,
                startedAt: startedAt,
                endedAt: endedAt,
                trigger: trigger,
                uploaded: uploaded,
                skipped: skipped,
                failed: failed,
                bytes: bytes,
                stopReason: stopReason,
              ),
          withReferenceMapper: (p0) => p0
              .map(
                (e) => (
                  e.readTable<$RunsTable, RunRow>(table),
                  BaseReferences<_$LedgerDatabase, $RunsTable, RunRow>(
                    db,
                    table,
                    e,
                  ),
                ),
              )
              .toList(),
          prefetchHooksCallback: null,
        ),
      );
}

typedef $$RunsTableProcessedTableManager =
    ProcessedTableManager<
      _$LedgerDatabase,
      $RunsTable,
      RunRow,
      $$RunsTableFilterComposer,
      $$RunsTableOrderingComposer,
      $$RunsTableAnnotationComposer,
      $$RunsTableCreateCompanionBuilder,
      $$RunsTableUpdateCompanionBuilder,
      (RunRow, BaseReferences<_$LedgerDatabase, $RunsTable, RunRow>),
      RunRow,
      PrefetchHooks Function()
    >;

class $LedgerDatabaseManager {
  final _$LedgerDatabase _db;
  $LedgerDatabaseManager(this._db);
  $$DevicesTableTableManager get devices =>
      $$DevicesTableTableManager(_db, _db.devices);
  $$AssetsTableTableManager get assets =>
      $$AssetsTableTableManager(_db, _db.assets);
  $$RunsTableTableManager get runs => $$RunsTableTableManager(_db, _db.runs);
}
