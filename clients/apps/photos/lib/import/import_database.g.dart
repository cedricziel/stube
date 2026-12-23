// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'import_database.dart';

// ignore_for_file: type=lint
class $ImportScopesTable extends ImportScopes
    with TableInfo<$ImportScopesTable, ImportScopeRow> {
  @override
  final GeneratedDatabase attachedDatabase;
  final String? _alias;
  $ImportScopesTable(this.attachedDatabase, [this._alias]);
  static const VerificationMeta _idMeta = const VerificationMeta('id');
  @override
  late final GeneratedColumn<int> id = GeneratedColumn<int>(
    'id',
    aliasedName,
    false,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
    $customConstraints: 'NOT NULL CHECK (id = 1)',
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
  static const VerificationMeta _signingOutMeta = const VerificationMeta(
    'signingOut',
  );
  @override
  late final GeneratedColumn<bool> signingOut = GeneratedColumn<bool>(
    'signing_out',
    aliasedName,
    false,
    type: DriftSqlType.bool,
    requiredDuringInsert: false,
    defaultConstraints: GeneratedColumn.constraintIsAlways(
      'CHECK ("signing_out" IN (0, 1))',
    ),
    defaultValue: const Constant(false),
  );
  static const VerificationMeta _epochMeta = const VerificationMeta('epoch');
  @override
  late final GeneratedColumn<int> epoch = GeneratedColumn<int>(
    'epoch',
    aliasedName,
    false,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
    defaultValue: const Constant(0),
  );
  static const VerificationMeta _teardownOwnerMeta = const VerificationMeta(
    'teardownOwner',
  );
  @override
  late final GeneratedColumn<String> teardownOwner = GeneratedColumn<String>(
    'teardown_owner',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _teardownLeaseAtMeta = const VerificationMeta(
    'teardownLeaseAt',
  );
  @override
  late final GeneratedColumn<int> teardownLeaseAt = GeneratedColumn<int>(
    'teardown_lease_at',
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
    signingOut,
    epoch,
    teardownOwner,
    teardownLeaseAt,
  ];
  @override
  String get aliasedName => _alias ?? actualTableName;
  @override
  String get actualTableName => $name;
  static const String $name = 'import_scope';
  @override
  VerificationContext validateIntegrity(
    Insertable<ImportScopeRow> instance, {
    bool isInserting = false,
  }) {
    final context = VerificationContext();
    final data = instance.toColumns(true);
    if (data.containsKey('id')) {
      context.handle(_idMeta, id.isAcceptableOrUnknown(data['id']!, _idMeta));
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
    if (data.containsKey('signing_out')) {
      context.handle(
        _signingOutMeta,
        signingOut.isAcceptableOrUnknown(data['signing_out']!, _signingOutMeta),
      );
    }
    if (data.containsKey('epoch')) {
      context.handle(
        _epochMeta,
        epoch.isAcceptableOrUnknown(data['epoch']!, _epochMeta),
      );
    }
    if (data.containsKey('teardown_owner')) {
      context.handle(
        _teardownOwnerMeta,
        teardownOwner.isAcceptableOrUnknown(
          data['teardown_owner']!,
          _teardownOwnerMeta,
        ),
      );
    }
    if (data.containsKey('teardown_lease_at')) {
      context.handle(
        _teardownLeaseAtMeta,
        teardownLeaseAt.isAcceptableOrUnknown(
          data['teardown_lease_at']!,
          _teardownLeaseAtMeta,
        ),
      );
    }
    return context;
  }

  @override
  Set<GeneratedColumn> get $primaryKey => {id};
  @override
  ImportScopeRow map(Map<String, dynamic> data, {String? tablePrefix}) {
    final effectivePrefix = tablePrefix != null ? '$tablePrefix.' : '';
    return ImportScopeRow(
      id: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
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
      signingOut: attachedDatabase.typeMapping.read(
        DriftSqlType.bool,
        data['${effectivePrefix}signing_out'],
      )!,
      epoch: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}epoch'],
      )!,
      teardownOwner: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}teardown_owner'],
      ),
      teardownLeaseAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}teardown_lease_at'],
      ),
    );
  }

  @override
  $ImportScopesTable createAlias(String alias) {
    return $ImportScopesTable(attachedDatabase, alias);
  }
}

class ImportScopeRow extends DataClass implements Insertable<ImportScopeRow> {
  /// Always 1.
  final int id;

  /// The server the file belongs to.
  final String server;

  /// The account's id on [server].
  final String account;

  /// Set, in the transaction that stops every batch, while the account signs
  /// out: no handle on this file takes a new batch, item or landing folder
  /// until the sign-out has finished or the account signed in again.
  final bool signingOut;

  /// Advanced when a sign-out ends or the account signs in again: a handle
  /// opened under an older epoch never writes again, so none revives silently.
  final int epoch;

  /// The one sign-out that is tearing the account down, by token. Taken in the
  /// transaction that sets [signingOut], cleared when the sign-out ends or gives
  /// up. Every destructive step of the teardown, and the end of the sign-out,
  /// run only while this is still the caller's token, so a second sign-out, a
  /// sign-in or a handle from before cannot undo or repeat it.
  final String? teardownOwner;

  /// When the owner last proved it was alive (milliseconds since the Unix epoch).
  /// A teardown whose lease ran out was cut off (a crash): another sign-out may
  /// take it over and finish it.
  final int? teardownLeaseAt;
  const ImportScopeRow({
    required this.id,
    required this.server,
    required this.account,
    required this.signingOut,
    required this.epoch,
    this.teardownOwner,
    this.teardownLeaseAt,
  });
  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    map['id'] = Variable<int>(id);
    map['server'] = Variable<String>(server);
    map['account'] = Variable<String>(account);
    map['signing_out'] = Variable<bool>(signingOut);
    map['epoch'] = Variable<int>(epoch);
    if (!nullToAbsent || teardownOwner != null) {
      map['teardown_owner'] = Variable<String>(teardownOwner);
    }
    if (!nullToAbsent || teardownLeaseAt != null) {
      map['teardown_lease_at'] = Variable<int>(teardownLeaseAt);
    }
    return map;
  }

  ImportScopesCompanion toCompanion(bool nullToAbsent) {
    return ImportScopesCompanion(
      id: Value(id),
      server: Value(server),
      account: Value(account),
      signingOut: Value(signingOut),
      epoch: Value(epoch),
      teardownOwner: teardownOwner == null && nullToAbsent
          ? const Value.absent()
          : Value(teardownOwner),
      teardownLeaseAt: teardownLeaseAt == null && nullToAbsent
          ? const Value.absent()
          : Value(teardownLeaseAt),
    );
  }

  factory ImportScopeRow.fromJson(
    Map<String, dynamic> json, {
    ValueSerializer? serializer,
  }) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return ImportScopeRow(
      id: serializer.fromJson<int>(json['id']),
      server: serializer.fromJson<String>(json['server']),
      account: serializer.fromJson<String>(json['account']),
      signingOut: serializer.fromJson<bool>(json['signingOut']),
      epoch: serializer.fromJson<int>(json['epoch']),
      teardownOwner: serializer.fromJson<String?>(json['teardownOwner']),
      teardownLeaseAt: serializer.fromJson<int?>(json['teardownLeaseAt']),
    );
  }
  @override
  Map<String, dynamic> toJson({ValueSerializer? serializer}) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return <String, dynamic>{
      'id': serializer.toJson<int>(id),
      'server': serializer.toJson<String>(server),
      'account': serializer.toJson<String>(account),
      'signingOut': serializer.toJson<bool>(signingOut),
      'epoch': serializer.toJson<int>(epoch),
      'teardownOwner': serializer.toJson<String?>(teardownOwner),
      'teardownLeaseAt': serializer.toJson<int?>(teardownLeaseAt),
    };
  }

  ImportScopeRow copyWith({
    int? id,
    String? server,
    String? account,
    bool? signingOut,
    int? epoch,
    Value<String?> teardownOwner = const Value.absent(),
    Value<int?> teardownLeaseAt = const Value.absent(),
  }) => ImportScopeRow(
    id: id ?? this.id,
    server: server ?? this.server,
    account: account ?? this.account,
    signingOut: signingOut ?? this.signingOut,
    epoch: epoch ?? this.epoch,
    teardownOwner: teardownOwner.present
        ? teardownOwner.value
        : this.teardownOwner,
    teardownLeaseAt: teardownLeaseAt.present
        ? teardownLeaseAt.value
        : this.teardownLeaseAt,
  );
  ImportScopeRow copyWithCompanion(ImportScopesCompanion data) {
    return ImportScopeRow(
      id: data.id.present ? data.id.value : this.id,
      server: data.server.present ? data.server.value : this.server,
      account: data.account.present ? data.account.value : this.account,
      signingOut: data.signingOut.present
          ? data.signingOut.value
          : this.signingOut,
      epoch: data.epoch.present ? data.epoch.value : this.epoch,
      teardownOwner: data.teardownOwner.present
          ? data.teardownOwner.value
          : this.teardownOwner,
      teardownLeaseAt: data.teardownLeaseAt.present
          ? data.teardownLeaseAt.value
          : this.teardownLeaseAt,
    );
  }

  @override
  String toString() {
    return (StringBuffer('ImportScopeRow(')
          ..write('id: $id, ')
          ..write('server: $server, ')
          ..write('account: $account, ')
          ..write('signingOut: $signingOut, ')
          ..write('epoch: $epoch, ')
          ..write('teardownOwner: $teardownOwner, ')
          ..write('teardownLeaseAt: $teardownLeaseAt')
          ..write(')'))
        .toString();
  }

  @override
  int get hashCode => Object.hash(
    id,
    server,
    account,
    signingOut,
    epoch,
    teardownOwner,
    teardownLeaseAt,
  );
  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      (other is ImportScopeRow &&
          other.id == this.id &&
          other.server == this.server &&
          other.account == this.account &&
          other.signingOut == this.signingOut &&
          other.epoch == this.epoch &&
          other.teardownOwner == this.teardownOwner &&
          other.teardownLeaseAt == this.teardownLeaseAt);
}

class ImportScopesCompanion extends UpdateCompanion<ImportScopeRow> {
  final Value<int> id;
  final Value<String> server;
  final Value<String> account;
  final Value<bool> signingOut;
  final Value<int> epoch;
  final Value<String?> teardownOwner;
  final Value<int?> teardownLeaseAt;
  const ImportScopesCompanion({
    this.id = const Value.absent(),
    this.server = const Value.absent(),
    this.account = const Value.absent(),
    this.signingOut = const Value.absent(),
    this.epoch = const Value.absent(),
    this.teardownOwner = const Value.absent(),
    this.teardownLeaseAt = const Value.absent(),
  });
  ImportScopesCompanion.insert({
    this.id = const Value.absent(),
    required String server,
    required String account,
    this.signingOut = const Value.absent(),
    this.epoch = const Value.absent(),
    this.teardownOwner = const Value.absent(),
    this.teardownLeaseAt = const Value.absent(),
  }) : server = Value(server),
       account = Value(account);
  static Insertable<ImportScopeRow> custom({
    Expression<int>? id,
    Expression<String>? server,
    Expression<String>? account,
    Expression<bool>? signingOut,
    Expression<int>? epoch,
    Expression<String>? teardownOwner,
    Expression<int>? teardownLeaseAt,
  }) {
    return RawValuesInsertable({
      if (id != null) 'id': id,
      if (server != null) 'server': server,
      if (account != null) 'account': account,
      if (signingOut != null) 'signing_out': signingOut,
      if (epoch != null) 'epoch': epoch,
      if (teardownOwner != null) 'teardown_owner': teardownOwner,
      if (teardownLeaseAt != null) 'teardown_lease_at': teardownLeaseAt,
    });
  }

  ImportScopesCompanion copyWith({
    Value<int>? id,
    Value<String>? server,
    Value<String>? account,
    Value<bool>? signingOut,
    Value<int>? epoch,
    Value<String?>? teardownOwner,
    Value<int?>? teardownLeaseAt,
  }) {
    return ImportScopesCompanion(
      id: id ?? this.id,
      server: server ?? this.server,
      account: account ?? this.account,
      signingOut: signingOut ?? this.signingOut,
      epoch: epoch ?? this.epoch,
      teardownOwner: teardownOwner ?? this.teardownOwner,
      teardownLeaseAt: teardownLeaseAt ?? this.teardownLeaseAt,
    );
  }

  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    if (id.present) {
      map['id'] = Variable<int>(id.value);
    }
    if (server.present) {
      map['server'] = Variable<String>(server.value);
    }
    if (account.present) {
      map['account'] = Variable<String>(account.value);
    }
    if (signingOut.present) {
      map['signing_out'] = Variable<bool>(signingOut.value);
    }
    if (epoch.present) {
      map['epoch'] = Variable<int>(epoch.value);
    }
    if (teardownOwner.present) {
      map['teardown_owner'] = Variable<String>(teardownOwner.value);
    }
    if (teardownLeaseAt.present) {
      map['teardown_lease_at'] = Variable<int>(teardownLeaseAt.value);
    }
    return map;
  }

  @override
  String toString() {
    return (StringBuffer('ImportScopesCompanion(')
          ..write('id: $id, ')
          ..write('server: $server, ')
          ..write('account: $account, ')
          ..write('signingOut: $signingOut, ')
          ..write('epoch: $epoch, ')
          ..write('teardownOwner: $teardownOwner, ')
          ..write('teardownLeaseAt: $teardownLeaseAt')
          ..write(')'))
        .toString();
  }
}

class $ImportBatchesTable extends ImportBatches
    with TableInfo<$ImportBatchesTable, ImportBatchRow> {
  @override
  final GeneratedDatabase attachedDatabase;
  final String? _alias;
  $ImportBatchesTable(this.attachedDatabase, [this._alias]);
  static const VerificationMeta _idMeta = const VerificationMeta('id');
  @override
  late final GeneratedColumn<String> id = GeneratedColumn<String>(
    'id',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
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
  static const VerificationMeta _confirmedAtMeta = const VerificationMeta(
    'confirmedAt',
  );
  @override
  late final GeneratedColumn<int> confirmedAt = GeneratedColumn<int>(
    'confirmed_at',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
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
  static const VerificationMeta _householdIdMeta = const VerificationMeta(
    'householdId',
  );
  @override
  late final GeneratedColumn<String> householdId = GeneratedColumn<String>(
    'household_id',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _albumIdMeta = const VerificationMeta(
    'albumId',
  );
  @override
  late final GeneratedColumn<String> albumId = GeneratedColumn<String>(
    'album_id',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _albumRoleMeta = const VerificationMeta(
    'albumRole',
  );
  @override
  late final GeneratedColumn<String> albumRole = GeneratedColumn<String>(
    'album_role',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _albumAckMeta = const VerificationMeta(
    'albumAck',
  );
  @override
  late final GeneratedColumn<String> albumAck = GeneratedColumn<String>(
    'album_ack',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _landingFolderMeta = const VerificationMeta(
    'landingFolder',
  );
  @override
  late final GeneratedColumn<String> landingFolder = GeneratedColumn<String>(
    'landing_folder',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _cellularOkMeta = const VerificationMeta(
    'cellularOk',
  );
  @override
  late final GeneratedColumn<bool> cellularOk = GeneratedColumn<bool>(
    'cellular_ok',
    aliasedName,
    false,
    type: DriftSqlType.bool,
    requiredDuringInsert: false,
    defaultConstraints: GeneratedColumn.constraintIsAlways(
      'CHECK ("cellular_ok" IN (0, 1))',
    ),
    defaultValue: const Constant(false),
  );
  static const VerificationMeta _stateMeta = const VerificationMeta('state');
  @override
  late final GeneratedColumn<String> state = GeneratedColumn<String>(
    'state',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
    defaultValue: const Constant('staged'),
  );
  static const VerificationMeta _reasonMeta = const VerificationMeta('reason');
  @override
  late final GeneratedColumn<String> reason = GeneratedColumn<String>(
    'reason',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _attentionSinceMeta = const VerificationMeta(
    'attentionSince',
  );
  @override
  late final GeneratedColumn<int> attentionSince = GeneratedColumn<int>(
    'attention_since',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  @override
  List<GeneratedColumn> get $columns => [
    id,
    createdAt,
    confirmedAt,
    server,
    account,
    householdId,
    albumId,
    albumRole,
    albumAck,
    landingFolder,
    cellularOk,
    state,
    reason,
    attentionSince,
  ];
  @override
  String get aliasedName => _alias ?? actualTableName;
  @override
  String get actualTableName => $name;
  static const String $name = 'import_batch';
  @override
  VerificationContext validateIntegrity(
    Insertable<ImportBatchRow> instance, {
    bool isInserting = false,
  }) {
    final context = VerificationContext();
    final data = instance.toColumns(true);
    if (data.containsKey('id')) {
      context.handle(_idMeta, id.isAcceptableOrUnknown(data['id']!, _idMeta));
    } else if (isInserting) {
      context.missing(_idMeta);
    }
    if (data.containsKey('created_at')) {
      context.handle(
        _createdAtMeta,
        createdAt.isAcceptableOrUnknown(data['created_at']!, _createdAtMeta),
      );
    } else if (isInserting) {
      context.missing(_createdAtMeta);
    }
    if (data.containsKey('confirmed_at')) {
      context.handle(
        _confirmedAtMeta,
        confirmedAt.isAcceptableOrUnknown(
          data['confirmed_at']!,
          _confirmedAtMeta,
        ),
      );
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
    if (data.containsKey('household_id')) {
      context.handle(
        _householdIdMeta,
        householdId.isAcceptableOrUnknown(
          data['household_id']!,
          _householdIdMeta,
        ),
      );
    } else if (isInserting) {
      context.missing(_householdIdMeta);
    }
    if (data.containsKey('album_id')) {
      context.handle(
        _albumIdMeta,
        albumId.isAcceptableOrUnknown(data['album_id']!, _albumIdMeta),
      );
    }
    if (data.containsKey('album_role')) {
      context.handle(
        _albumRoleMeta,
        albumRole.isAcceptableOrUnknown(data['album_role']!, _albumRoleMeta),
      );
    }
    if (data.containsKey('album_ack')) {
      context.handle(
        _albumAckMeta,
        albumAck.isAcceptableOrUnknown(data['album_ack']!, _albumAckMeta),
      );
    }
    if (data.containsKey('landing_folder')) {
      context.handle(
        _landingFolderMeta,
        landingFolder.isAcceptableOrUnknown(
          data['landing_folder']!,
          _landingFolderMeta,
        ),
      );
    }
    if (data.containsKey('cellular_ok')) {
      context.handle(
        _cellularOkMeta,
        cellularOk.isAcceptableOrUnknown(data['cellular_ok']!, _cellularOkMeta),
      );
    }
    if (data.containsKey('state')) {
      context.handle(
        _stateMeta,
        state.isAcceptableOrUnknown(data['state']!, _stateMeta),
      );
    }
    if (data.containsKey('reason')) {
      context.handle(
        _reasonMeta,
        reason.isAcceptableOrUnknown(data['reason']!, _reasonMeta),
      );
    }
    if (data.containsKey('attention_since')) {
      context.handle(
        _attentionSinceMeta,
        attentionSince.isAcceptableOrUnknown(
          data['attention_since']!,
          _attentionSinceMeta,
        ),
      );
    }
    return context;
  }

  @override
  Set<GeneratedColumn> get $primaryKey => {id};
  @override
  ImportBatchRow map(Map<String, dynamic> data, {String? tablePrefix}) {
    final effectivePrefix = tablePrefix != null ? '$tablePrefix.' : '';
    return ImportBatchRow(
      id: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}id'],
      )!,
      createdAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}created_at'],
      )!,
      confirmedAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}confirmed_at'],
      ),
      server: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}server'],
      )!,
      account: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}account'],
      )!,
      householdId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}household_id'],
      )!,
      albumId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}album_id'],
      ),
      albumRole: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}album_role'],
      ),
      albumAck: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}album_ack'],
      ),
      landingFolder: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}landing_folder'],
      ),
      cellularOk: attachedDatabase.typeMapping.read(
        DriftSqlType.bool,
        data['${effectivePrefix}cellular_ok'],
      )!,
      state: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}state'],
      )!,
      reason: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}reason'],
      ),
      attentionSince: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}attention_since'],
      ),
    );
  }

  @override
  $ImportBatchesTable createAlias(String alias) {
    return $ImportBatchesTable(attachedDatabase, alias);
  }
}

class ImportBatchRow extends DataClass implements Insertable<ImportBatchRow> {
  /// The batch's id (app-generated).
  final String id;

  /// When the share arrived.
  final int createdAt;

  /// When the person confirmed it; empty until then.
  final int? confirmedAt;

  /// The server the account signed in to.
  final String server;

  /// The account's id on [server].
  final String account;

  /// The household the files are imported into.
  final String householdId;

  /// The album the person chose; empty means private, no album.
  final String? albumId;

  /// The role the album list reported for [albumId] when it was chosen.
  final String? albumRole;

  /// The acknowledgement that the album's audience cannot be checked: the album
  /// id and the time, once the person gave it.
  final String? albumAck;

  /// The landing folder the batch imports into, once one is chosen.
  final String? landingFolder;

  /// Whether the person allowed mobile data for this share, and this share
  /// only (design D10).
  final bool cellularOk;

  /// The batch's state.
  final String state;

  /// The named cause of a held or failed batch, never raw error text.
  final String? reason;

  /// Since when the batch has needed the person's decision.
  final int? attentionSince;
  const ImportBatchRow({
    required this.id,
    required this.createdAt,
    this.confirmedAt,
    required this.server,
    required this.account,
    required this.householdId,
    this.albumId,
    this.albumRole,
    this.albumAck,
    this.landingFolder,
    required this.cellularOk,
    required this.state,
    this.reason,
    this.attentionSince,
  });
  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    map['id'] = Variable<String>(id);
    map['created_at'] = Variable<int>(createdAt);
    if (!nullToAbsent || confirmedAt != null) {
      map['confirmed_at'] = Variable<int>(confirmedAt);
    }
    map['server'] = Variable<String>(server);
    map['account'] = Variable<String>(account);
    map['household_id'] = Variable<String>(householdId);
    if (!nullToAbsent || albumId != null) {
      map['album_id'] = Variable<String>(albumId);
    }
    if (!nullToAbsent || albumRole != null) {
      map['album_role'] = Variable<String>(albumRole);
    }
    if (!nullToAbsent || albumAck != null) {
      map['album_ack'] = Variable<String>(albumAck);
    }
    if (!nullToAbsent || landingFolder != null) {
      map['landing_folder'] = Variable<String>(landingFolder);
    }
    map['cellular_ok'] = Variable<bool>(cellularOk);
    map['state'] = Variable<String>(state);
    if (!nullToAbsent || reason != null) {
      map['reason'] = Variable<String>(reason);
    }
    if (!nullToAbsent || attentionSince != null) {
      map['attention_since'] = Variable<int>(attentionSince);
    }
    return map;
  }

  ImportBatchesCompanion toCompanion(bool nullToAbsent) {
    return ImportBatchesCompanion(
      id: Value(id),
      createdAt: Value(createdAt),
      confirmedAt: confirmedAt == null && nullToAbsent
          ? const Value.absent()
          : Value(confirmedAt),
      server: Value(server),
      account: Value(account),
      householdId: Value(householdId),
      albumId: albumId == null && nullToAbsent
          ? const Value.absent()
          : Value(albumId),
      albumRole: albumRole == null && nullToAbsent
          ? const Value.absent()
          : Value(albumRole),
      albumAck: albumAck == null && nullToAbsent
          ? const Value.absent()
          : Value(albumAck),
      landingFolder: landingFolder == null && nullToAbsent
          ? const Value.absent()
          : Value(landingFolder),
      cellularOk: Value(cellularOk),
      state: Value(state),
      reason: reason == null && nullToAbsent
          ? const Value.absent()
          : Value(reason),
      attentionSince: attentionSince == null && nullToAbsent
          ? const Value.absent()
          : Value(attentionSince),
    );
  }

  factory ImportBatchRow.fromJson(
    Map<String, dynamic> json, {
    ValueSerializer? serializer,
  }) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return ImportBatchRow(
      id: serializer.fromJson<String>(json['id']),
      createdAt: serializer.fromJson<int>(json['createdAt']),
      confirmedAt: serializer.fromJson<int?>(json['confirmedAt']),
      server: serializer.fromJson<String>(json['server']),
      account: serializer.fromJson<String>(json['account']),
      householdId: serializer.fromJson<String>(json['householdId']),
      albumId: serializer.fromJson<String?>(json['albumId']),
      albumRole: serializer.fromJson<String?>(json['albumRole']),
      albumAck: serializer.fromJson<String?>(json['albumAck']),
      landingFolder: serializer.fromJson<String?>(json['landingFolder']),
      cellularOk: serializer.fromJson<bool>(json['cellularOk']),
      state: serializer.fromJson<String>(json['state']),
      reason: serializer.fromJson<String?>(json['reason']),
      attentionSince: serializer.fromJson<int?>(json['attentionSince']),
    );
  }
  @override
  Map<String, dynamic> toJson({ValueSerializer? serializer}) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return <String, dynamic>{
      'id': serializer.toJson<String>(id),
      'createdAt': serializer.toJson<int>(createdAt),
      'confirmedAt': serializer.toJson<int?>(confirmedAt),
      'server': serializer.toJson<String>(server),
      'account': serializer.toJson<String>(account),
      'householdId': serializer.toJson<String>(householdId),
      'albumId': serializer.toJson<String?>(albumId),
      'albumRole': serializer.toJson<String?>(albumRole),
      'albumAck': serializer.toJson<String?>(albumAck),
      'landingFolder': serializer.toJson<String?>(landingFolder),
      'cellularOk': serializer.toJson<bool>(cellularOk),
      'state': serializer.toJson<String>(state),
      'reason': serializer.toJson<String?>(reason),
      'attentionSince': serializer.toJson<int?>(attentionSince),
    };
  }

  ImportBatchRow copyWith({
    String? id,
    int? createdAt,
    Value<int?> confirmedAt = const Value.absent(),
    String? server,
    String? account,
    String? householdId,
    Value<String?> albumId = const Value.absent(),
    Value<String?> albumRole = const Value.absent(),
    Value<String?> albumAck = const Value.absent(),
    Value<String?> landingFolder = const Value.absent(),
    bool? cellularOk,
    String? state,
    Value<String?> reason = const Value.absent(),
    Value<int?> attentionSince = const Value.absent(),
  }) => ImportBatchRow(
    id: id ?? this.id,
    createdAt: createdAt ?? this.createdAt,
    confirmedAt: confirmedAt.present ? confirmedAt.value : this.confirmedAt,
    server: server ?? this.server,
    account: account ?? this.account,
    householdId: householdId ?? this.householdId,
    albumId: albumId.present ? albumId.value : this.albumId,
    albumRole: albumRole.present ? albumRole.value : this.albumRole,
    albumAck: albumAck.present ? albumAck.value : this.albumAck,
    landingFolder: landingFolder.present
        ? landingFolder.value
        : this.landingFolder,
    cellularOk: cellularOk ?? this.cellularOk,
    state: state ?? this.state,
    reason: reason.present ? reason.value : this.reason,
    attentionSince: attentionSince.present
        ? attentionSince.value
        : this.attentionSince,
  );
  ImportBatchRow copyWithCompanion(ImportBatchesCompanion data) {
    return ImportBatchRow(
      id: data.id.present ? data.id.value : this.id,
      createdAt: data.createdAt.present ? data.createdAt.value : this.createdAt,
      confirmedAt: data.confirmedAt.present
          ? data.confirmedAt.value
          : this.confirmedAt,
      server: data.server.present ? data.server.value : this.server,
      account: data.account.present ? data.account.value : this.account,
      householdId: data.householdId.present
          ? data.householdId.value
          : this.householdId,
      albumId: data.albumId.present ? data.albumId.value : this.albumId,
      albumRole: data.albumRole.present ? data.albumRole.value : this.albumRole,
      albumAck: data.albumAck.present ? data.albumAck.value : this.albumAck,
      landingFolder: data.landingFolder.present
          ? data.landingFolder.value
          : this.landingFolder,
      cellularOk: data.cellularOk.present
          ? data.cellularOk.value
          : this.cellularOk,
      state: data.state.present ? data.state.value : this.state,
      reason: data.reason.present ? data.reason.value : this.reason,
      attentionSince: data.attentionSince.present
          ? data.attentionSince.value
          : this.attentionSince,
    );
  }

  @override
  String toString() {
    return (StringBuffer('ImportBatchRow(')
          ..write('id: $id, ')
          ..write('createdAt: $createdAt, ')
          ..write('confirmedAt: $confirmedAt, ')
          ..write('server: $server, ')
          ..write('account: $account, ')
          ..write('householdId: $householdId, ')
          ..write('albumId: $albumId, ')
          ..write('albumRole: $albumRole, ')
          ..write('albumAck: $albumAck, ')
          ..write('landingFolder: $landingFolder, ')
          ..write('cellularOk: $cellularOk, ')
          ..write('state: $state, ')
          ..write('reason: $reason, ')
          ..write('attentionSince: $attentionSince')
          ..write(')'))
        .toString();
  }

  @override
  int get hashCode => Object.hash(
    id,
    createdAt,
    confirmedAt,
    server,
    account,
    householdId,
    albumId,
    albumRole,
    albumAck,
    landingFolder,
    cellularOk,
    state,
    reason,
    attentionSince,
  );
  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      (other is ImportBatchRow &&
          other.id == this.id &&
          other.createdAt == this.createdAt &&
          other.confirmedAt == this.confirmedAt &&
          other.server == this.server &&
          other.account == this.account &&
          other.householdId == this.householdId &&
          other.albumId == this.albumId &&
          other.albumRole == this.albumRole &&
          other.albumAck == this.albumAck &&
          other.landingFolder == this.landingFolder &&
          other.cellularOk == this.cellularOk &&
          other.state == this.state &&
          other.reason == this.reason &&
          other.attentionSince == this.attentionSince);
}

class ImportBatchesCompanion extends UpdateCompanion<ImportBatchRow> {
  final Value<String> id;
  final Value<int> createdAt;
  final Value<int?> confirmedAt;
  final Value<String> server;
  final Value<String> account;
  final Value<String> householdId;
  final Value<String?> albumId;
  final Value<String?> albumRole;
  final Value<String?> albumAck;
  final Value<String?> landingFolder;
  final Value<bool> cellularOk;
  final Value<String> state;
  final Value<String?> reason;
  final Value<int?> attentionSince;
  final Value<int> rowid;
  const ImportBatchesCompanion({
    this.id = const Value.absent(),
    this.createdAt = const Value.absent(),
    this.confirmedAt = const Value.absent(),
    this.server = const Value.absent(),
    this.account = const Value.absent(),
    this.householdId = const Value.absent(),
    this.albumId = const Value.absent(),
    this.albumRole = const Value.absent(),
    this.albumAck = const Value.absent(),
    this.landingFolder = const Value.absent(),
    this.cellularOk = const Value.absent(),
    this.state = const Value.absent(),
    this.reason = const Value.absent(),
    this.attentionSince = const Value.absent(),
    this.rowid = const Value.absent(),
  });
  ImportBatchesCompanion.insert({
    required String id,
    required int createdAt,
    this.confirmedAt = const Value.absent(),
    required String server,
    required String account,
    required String householdId,
    this.albumId = const Value.absent(),
    this.albumRole = const Value.absent(),
    this.albumAck = const Value.absent(),
    this.landingFolder = const Value.absent(),
    this.cellularOk = const Value.absent(),
    this.state = const Value.absent(),
    this.reason = const Value.absent(),
    this.attentionSince = const Value.absent(),
    this.rowid = const Value.absent(),
  }) : id = Value(id),
       createdAt = Value(createdAt),
       server = Value(server),
       account = Value(account),
       householdId = Value(householdId);
  static Insertable<ImportBatchRow> custom({
    Expression<String>? id,
    Expression<int>? createdAt,
    Expression<int>? confirmedAt,
    Expression<String>? server,
    Expression<String>? account,
    Expression<String>? householdId,
    Expression<String>? albumId,
    Expression<String>? albumRole,
    Expression<String>? albumAck,
    Expression<String>? landingFolder,
    Expression<bool>? cellularOk,
    Expression<String>? state,
    Expression<String>? reason,
    Expression<int>? attentionSince,
    Expression<int>? rowid,
  }) {
    return RawValuesInsertable({
      if (id != null) 'id': id,
      if (createdAt != null) 'created_at': createdAt,
      if (confirmedAt != null) 'confirmed_at': confirmedAt,
      if (server != null) 'server': server,
      if (account != null) 'account': account,
      if (householdId != null) 'household_id': householdId,
      if (albumId != null) 'album_id': albumId,
      if (albumRole != null) 'album_role': albumRole,
      if (albumAck != null) 'album_ack': albumAck,
      if (landingFolder != null) 'landing_folder': landingFolder,
      if (cellularOk != null) 'cellular_ok': cellularOk,
      if (state != null) 'state': state,
      if (reason != null) 'reason': reason,
      if (attentionSince != null) 'attention_since': attentionSince,
      if (rowid != null) 'rowid': rowid,
    });
  }

  ImportBatchesCompanion copyWith({
    Value<String>? id,
    Value<int>? createdAt,
    Value<int?>? confirmedAt,
    Value<String>? server,
    Value<String>? account,
    Value<String>? householdId,
    Value<String?>? albumId,
    Value<String?>? albumRole,
    Value<String?>? albumAck,
    Value<String?>? landingFolder,
    Value<bool>? cellularOk,
    Value<String>? state,
    Value<String?>? reason,
    Value<int?>? attentionSince,
    Value<int>? rowid,
  }) {
    return ImportBatchesCompanion(
      id: id ?? this.id,
      createdAt: createdAt ?? this.createdAt,
      confirmedAt: confirmedAt ?? this.confirmedAt,
      server: server ?? this.server,
      account: account ?? this.account,
      householdId: householdId ?? this.householdId,
      albumId: albumId ?? this.albumId,
      albumRole: albumRole ?? this.albumRole,
      albumAck: albumAck ?? this.albumAck,
      landingFolder: landingFolder ?? this.landingFolder,
      cellularOk: cellularOk ?? this.cellularOk,
      state: state ?? this.state,
      reason: reason ?? this.reason,
      attentionSince: attentionSince ?? this.attentionSince,
      rowid: rowid ?? this.rowid,
    );
  }

  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    if (id.present) {
      map['id'] = Variable<String>(id.value);
    }
    if (createdAt.present) {
      map['created_at'] = Variable<int>(createdAt.value);
    }
    if (confirmedAt.present) {
      map['confirmed_at'] = Variable<int>(confirmedAt.value);
    }
    if (server.present) {
      map['server'] = Variable<String>(server.value);
    }
    if (account.present) {
      map['account'] = Variable<String>(account.value);
    }
    if (householdId.present) {
      map['household_id'] = Variable<String>(householdId.value);
    }
    if (albumId.present) {
      map['album_id'] = Variable<String>(albumId.value);
    }
    if (albumRole.present) {
      map['album_role'] = Variable<String>(albumRole.value);
    }
    if (albumAck.present) {
      map['album_ack'] = Variable<String>(albumAck.value);
    }
    if (landingFolder.present) {
      map['landing_folder'] = Variable<String>(landingFolder.value);
    }
    if (cellularOk.present) {
      map['cellular_ok'] = Variable<bool>(cellularOk.value);
    }
    if (state.present) {
      map['state'] = Variable<String>(state.value);
    }
    if (reason.present) {
      map['reason'] = Variable<String>(reason.value);
    }
    if (attentionSince.present) {
      map['attention_since'] = Variable<int>(attentionSince.value);
    }
    if (rowid.present) {
      map['rowid'] = Variable<int>(rowid.value);
    }
    return map;
  }

  @override
  String toString() {
    return (StringBuffer('ImportBatchesCompanion(')
          ..write('id: $id, ')
          ..write('createdAt: $createdAt, ')
          ..write('confirmedAt: $confirmedAt, ')
          ..write('server: $server, ')
          ..write('account: $account, ')
          ..write('householdId: $householdId, ')
          ..write('albumId: $albumId, ')
          ..write('albumRole: $albumRole, ')
          ..write('albumAck: $albumAck, ')
          ..write('landingFolder: $landingFolder, ')
          ..write('cellularOk: $cellularOk, ')
          ..write('state: $state, ')
          ..write('reason: $reason, ')
          ..write('attentionSince: $attentionSince, ')
          ..write('rowid: $rowid')
          ..write(')'))
        .toString();
  }
}

class $ImportItemsTable extends ImportItems
    with TableInfo<$ImportItemsTable, ImportItemRow> {
  @override
  final GeneratedDatabase attachedDatabase;
  final String? _alias;
  $ImportItemsTable(this.attachedDatabase, [this._alias]);
  static const VerificationMeta _idMeta = const VerificationMeta('id');
  @override
  late final GeneratedColumn<String> id = GeneratedColumn<String>(
    'id',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _batchIdMeta = const VerificationMeta(
    'batchId',
  );
  @override
  late final GeneratedColumn<String> batchId = GeneratedColumn<String>(
    'batch_id',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _groupIdMeta = const VerificationMeta(
    'groupId',
  );
  @override
  late final GeneratedColumn<String> groupId = GeneratedColumn<String>(
    'group_id',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _partMeta = const VerificationMeta('part');
  @override
  late final GeneratedColumn<String> part = GeneratedColumn<String>(
    'part',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
    $customConstraints:
        'NOT NULL CHECK (part IN (\'single\', \'still\', \'motion\'))',
  );
  static const VerificationMeta _stagedNameMeta = const VerificationMeta(
    'stagedName',
  );
  @override
  late final GeneratedColumn<String> stagedName = GeneratedColumn<String>(
    'staged_name',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _displayNameMeta = const VerificationMeta(
    'displayName',
  );
  @override
  late final GeneratedColumn<String> displayName = GeneratedColumn<String>(
    'display_name',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _mediaTypeMeta = const VerificationMeta(
    'mediaType',
  );
  @override
  late final GeneratedColumn<String> mediaType = GeneratedColumn<String>(
    'media_type',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _sizeMeta = const VerificationMeta('size');
  @override
  late final GeneratedColumn<int> size = GeneratedColumn<int>(
    'size',
    aliasedName,
    false,
    type: DriftSqlType.int,
    requiredDuringInsert: true,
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
  static const VerificationMeta _stateMeta = const VerificationMeta('state');
  @override
  late final GeneratedColumn<String> state = GeneratedColumn<String>(
    'state',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
    $customConstraints: 'NOT NULL DEFAULT \'staged\' CHECK (state IN (\'staged\', \'hashing\', \'waiting_network\', \'uploading\', \'linking\', \'waiting_asset\', \'adding_to_album\', \'done\', \'held\', \'skipped\', \'failed\', \'cancelled\'))',
    defaultValue: const CustomExpression('\'staged\''),
  );
  static const VerificationMeta _reasonMeta = const VerificationMeta('reason');
  @override
  late final GeneratedColumn<String> reason = GeneratedColumn<String>(
    'reason',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _uploadKeyMeta = const VerificationMeta(
    'uploadKey',
  );
  @override
  late final GeneratedColumn<String> uploadKey = GeneratedColumn<String>(
    'upload_key',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
    defaultConstraints: GeneratedColumn.constraintIsAlways('UNIQUE'),
  );
  static const VerificationMeta _uploadPathMeta = const VerificationMeta(
    'uploadPath',
  );
  @override
  late final GeneratedColumn<String> uploadPath = GeneratedColumn<String>(
    'upload_path',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _createKeyMeta = const VerificationMeta(
    'createKey',
  );
  @override
  late final GeneratedColumn<String> createKey = GeneratedColumn<String>(
    'create_key',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
    defaultConstraints: GeneratedColumn.constraintIsAlways('UNIQUE'),
  );
  static const VerificationMeta _createKeyRenameMeta = const VerificationMeta(
    'createKeyRename',
  );
  @override
  late final GeneratedColumn<String> createKeyRename = GeneratedColumn<String>(
    'create_key_rename',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
    defaultConstraints: GeneratedColumn.constraintIsAlways('UNIQUE'),
  );
  static const VerificationMeta _addKeyMeta = const VerificationMeta('addKey');
  @override
  late final GeneratedColumn<String> addKey = GeneratedColumn<String>(
    'add_key',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
    defaultConstraints: GeneratedColumn.constraintIsAlways('UNIQUE'),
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
  static const VerificationMeta _assetIdMeta = const VerificationMeta(
    'assetId',
  );
  @override
  late final GeneratedColumn<String> assetId = GeneratedColumn<String>(
    'asset_id',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _albumAddedMeta = const VerificationMeta(
    'albumAdded',
  );
  @override
  late final GeneratedColumn<bool> albumAdded = GeneratedColumn<bool>(
    'album_added',
    aliasedName,
    false,
    type: DriftSqlType.bool,
    requiredDuringInsert: false,
    defaultConstraints: GeneratedColumn.constraintIsAlways(
      'CHECK ("album_added" IN (0, 1))',
    ),
    defaultValue: const Constant(false),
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
  static const VerificationMeta _nextAttemptAtMeta = const VerificationMeta(
    'nextAttemptAt',
  );
  @override
  late final GeneratedColumn<int> nextAttemptAt = GeneratedColumn<int>(
    'next_attempt_at',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _keyReplacedMeta = const VerificationMeta(
    'keyReplaced',
  );
  @override
  late final GeneratedColumn<String> keyReplaced = GeneratedColumn<String>(
    'key_replaced',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _createParentMeta = const VerificationMeta(
    'createParent',
  );
  @override
  late final GeneratedColumn<String> createParent = GeneratedColumn<String>(
    'create_parent',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _blobMissesMeta = const VerificationMeta(
    'blobMisses',
  );
  @override
  late final GeneratedColumn<int> blobMisses = GeneratedColumn<int>(
    'blob_misses',
    aliasedName,
    false,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
    defaultValue: const Constant(0),
  );
  static const VerificationMeta _assetWaitSinceMeta = const VerificationMeta(
    'assetWaitSince',
  );
  @override
  late final GeneratedColumn<int> assetWaitSince = GeneratedColumn<int>(
    'asset_wait_since',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _retriedAtMeta = const VerificationMeta(
    'retriedAt',
  );
  @override
  late final GeneratedColumn<int> retriedAt = GeneratedColumn<int>(
    'retried_at',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  @override
  List<GeneratedColumn> get $columns => [
    id,
    batchId,
    groupId,
    part,
    stagedName,
    displayName,
    mediaType,
    size,
    blake3,
    state,
    reason,
    uploadKey,
    uploadPath,
    createKey,
    createKeyRename,
    addKey,
    fileId,
    assetId,
    albumAdded,
    attempts,
    nextAttemptAt,
    keyReplaced,
    createParent,
    blobMisses,
    assetWaitSince,
    retriedAt,
  ];
  @override
  String get aliasedName => _alias ?? actualTableName;
  @override
  String get actualTableName => $name;
  static const String $name = 'import_item';
  @override
  VerificationContext validateIntegrity(
    Insertable<ImportItemRow> instance, {
    bool isInserting = false,
  }) {
    final context = VerificationContext();
    final data = instance.toColumns(true);
    if (data.containsKey('id')) {
      context.handle(_idMeta, id.isAcceptableOrUnknown(data['id']!, _idMeta));
    } else if (isInserting) {
      context.missing(_idMeta);
    }
    if (data.containsKey('batch_id')) {
      context.handle(
        _batchIdMeta,
        batchId.isAcceptableOrUnknown(data['batch_id']!, _batchIdMeta),
      );
    } else if (isInserting) {
      context.missing(_batchIdMeta);
    }
    if (data.containsKey('group_id')) {
      context.handle(
        _groupIdMeta,
        groupId.isAcceptableOrUnknown(data['group_id']!, _groupIdMeta),
      );
    }
    if (data.containsKey('part')) {
      context.handle(
        _partMeta,
        part.isAcceptableOrUnknown(data['part']!, _partMeta),
      );
    } else if (isInserting) {
      context.missing(_partMeta);
    }
    if (data.containsKey('staged_name')) {
      context.handle(
        _stagedNameMeta,
        stagedName.isAcceptableOrUnknown(data['staged_name']!, _stagedNameMeta),
      );
    } else if (isInserting) {
      context.missing(_stagedNameMeta);
    }
    if (data.containsKey('display_name')) {
      context.handle(
        _displayNameMeta,
        displayName.isAcceptableOrUnknown(
          data['display_name']!,
          _displayNameMeta,
        ),
      );
    } else if (isInserting) {
      context.missing(_displayNameMeta);
    }
    if (data.containsKey('media_type')) {
      context.handle(
        _mediaTypeMeta,
        mediaType.isAcceptableOrUnknown(data['media_type']!, _mediaTypeMeta),
      );
    } else if (isInserting) {
      context.missing(_mediaTypeMeta);
    }
    if (data.containsKey('size')) {
      context.handle(
        _sizeMeta,
        size.isAcceptableOrUnknown(data['size']!, _sizeMeta),
      );
    } else if (isInserting) {
      context.missing(_sizeMeta);
    }
    if (data.containsKey('blake3')) {
      context.handle(
        _blake3Meta,
        blake3.isAcceptableOrUnknown(data['blake3']!, _blake3Meta),
      );
    }
    if (data.containsKey('state')) {
      context.handle(
        _stateMeta,
        state.isAcceptableOrUnknown(data['state']!, _stateMeta),
      );
    }
    if (data.containsKey('reason')) {
      context.handle(
        _reasonMeta,
        reason.isAcceptableOrUnknown(data['reason']!, _reasonMeta),
      );
    }
    if (data.containsKey('upload_key')) {
      context.handle(
        _uploadKeyMeta,
        uploadKey.isAcceptableOrUnknown(data['upload_key']!, _uploadKeyMeta),
      );
    }
    if (data.containsKey('upload_path')) {
      context.handle(
        _uploadPathMeta,
        uploadPath.isAcceptableOrUnknown(data['upload_path']!, _uploadPathMeta),
      );
    }
    if (data.containsKey('create_key')) {
      context.handle(
        _createKeyMeta,
        createKey.isAcceptableOrUnknown(data['create_key']!, _createKeyMeta),
      );
    } else if (isInserting) {
      context.missing(_createKeyMeta);
    }
    if (data.containsKey('create_key_rename')) {
      context.handle(
        _createKeyRenameMeta,
        createKeyRename.isAcceptableOrUnknown(
          data['create_key_rename']!,
          _createKeyRenameMeta,
        ),
      );
    }
    if (data.containsKey('add_key')) {
      context.handle(
        _addKeyMeta,
        addKey.isAcceptableOrUnknown(data['add_key']!, _addKeyMeta),
      );
    } else if (isInserting) {
      context.missing(_addKeyMeta);
    }
    if (data.containsKey('file_id')) {
      context.handle(
        _fileIdMeta,
        fileId.isAcceptableOrUnknown(data['file_id']!, _fileIdMeta),
      );
    }
    if (data.containsKey('asset_id')) {
      context.handle(
        _assetIdMeta,
        assetId.isAcceptableOrUnknown(data['asset_id']!, _assetIdMeta),
      );
    }
    if (data.containsKey('album_added')) {
      context.handle(
        _albumAddedMeta,
        albumAdded.isAcceptableOrUnknown(data['album_added']!, _albumAddedMeta),
      );
    }
    if (data.containsKey('attempts')) {
      context.handle(
        _attemptsMeta,
        attempts.isAcceptableOrUnknown(data['attempts']!, _attemptsMeta),
      );
    }
    if (data.containsKey('next_attempt_at')) {
      context.handle(
        _nextAttemptAtMeta,
        nextAttemptAt.isAcceptableOrUnknown(
          data['next_attempt_at']!,
          _nextAttemptAtMeta,
        ),
      );
    }
    if (data.containsKey('key_replaced')) {
      context.handle(
        _keyReplacedMeta,
        keyReplaced.isAcceptableOrUnknown(
          data['key_replaced']!,
          _keyReplacedMeta,
        ),
      );
    }
    if (data.containsKey('create_parent')) {
      context.handle(
        _createParentMeta,
        createParent.isAcceptableOrUnknown(
          data['create_parent']!,
          _createParentMeta,
        ),
      );
    }
    if (data.containsKey('blob_misses')) {
      context.handle(
        _blobMissesMeta,
        blobMisses.isAcceptableOrUnknown(data['blob_misses']!, _blobMissesMeta),
      );
    }
    if (data.containsKey('asset_wait_since')) {
      context.handle(
        _assetWaitSinceMeta,
        assetWaitSince.isAcceptableOrUnknown(
          data['asset_wait_since']!,
          _assetWaitSinceMeta,
        ),
      );
    }
    if (data.containsKey('retried_at')) {
      context.handle(
        _retriedAtMeta,
        retriedAt.isAcceptableOrUnknown(data['retried_at']!, _retriedAtMeta),
      );
    }
    return context;
  }

  @override
  Set<GeneratedColumn> get $primaryKey => {id};
  @override
  ImportItemRow map(Map<String, dynamic> data, {String? tablePrefix}) {
    final effectivePrefix = tablePrefix != null ? '$tablePrefix.' : '';
    return ImportItemRow(
      id: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}id'],
      )!,
      batchId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}batch_id'],
      )!,
      groupId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}group_id'],
      ),
      part: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}part'],
      )!,
      stagedName: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}staged_name'],
      )!,
      displayName: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}display_name'],
      )!,
      mediaType: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}media_type'],
      )!,
      size: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}size'],
      )!,
      blake3: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}blake3'],
      ),
      state: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}state'],
      )!,
      reason: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}reason'],
      ),
      uploadKey: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}upload_key'],
      ),
      uploadPath: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}upload_path'],
      ),
      createKey: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}create_key'],
      )!,
      createKeyRename: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}create_key_rename'],
      ),
      addKey: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}add_key'],
      )!,
      fileId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}file_id'],
      ),
      assetId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}asset_id'],
      ),
      albumAdded: attachedDatabase.typeMapping.read(
        DriftSqlType.bool,
        data['${effectivePrefix}album_added'],
      )!,
      attempts: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}attempts'],
      )!,
      nextAttemptAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}next_attempt_at'],
      ),
      keyReplaced: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}key_replaced'],
      ),
      createParent: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}create_parent'],
      ),
      blobMisses: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}blob_misses'],
      )!,
      assetWaitSince: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}asset_wait_since'],
      ),
      retriedAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}retried_at'],
      ),
    );
  }

  @override
  $ImportItemsTable createAlias(String alias) {
    return $ImportItemsTable(attachedDatabase, alias);
  }
}

class ImportItemRow extends DataClass implements Insertable<ImportItemRow> {
  /// The item's id (app-generated); also the uploader's item key.
  final String id;

  /// The [ImportBatches.id] this item belongs to.
  final String batchId;

  /// Ties the still and motion parts of one Live Photo together.
  final String? groupId;

  /// One of [importItemParts].
  final String part;

  /// The name of the staged copy in the app's staging directory.
  final String stagedName;

  /// The name shown to the person and given to the Files entry.
  final String displayName;

  /// The file's media type.
  final String mediaType;

  /// Byte length of the staged copy.
  final int size;

  /// BLAKE3 of the staged copy, lowercase hex, once hashed.
  final String? blake3;

  /// One of [importItemStates].
  final String state;

  /// The named cause of a held or failed item, never raw error text.
  final String? reason;

  /// The resumable upload's idempotency key, stored before the request is sent.
  final String? uploadKey;

  /// The resumable upload's server path, once the server created it.
  final String? uploadPath;

  /// Key of the `POST /files` request that fails on a name conflict.
  final String createKey;

  /// Key of the `POST /files` request that renames on a conflict; written
  /// before that request is sent, never changed after.
  final String? createKeyRename;

  /// Key of the request that adds the asset to the album.
  final String addKey;

  /// The Files entry the item is linked to.
  final String? fileId;

  /// The Photos asset the linked file became.
  final String? assetId;

  /// Whether the asset joined the album.
  final bool albumAdded;

  /// Item-level failures counted so far.
  final int attempts;

  /// Earliest time of the next attempt.
  final int? nextAttemptAt;

  /// The last deliberate key replacement or restage, as a fixed code such as
  /// `add_key:album_changed`; empty while every key is its first.
  final String? keyReplaced;

  /// The landing folder the keys of the create requests were last claimed for:
  /// the parent in their bodies. A body is fixed per key, so a key is never used
  /// for another parent; null until a create is first claimed.
  final String? createParent;

  /// How often the server said the item's blob is missing after the app
  /// believed it was uploaded (a `404` of the create, folder fine).
  final int blobMisses;

  /// When the album step first looked for the item's asset (epoch ms); the wait
  /// for the asset is bounded from here (design D6). Null until then.
  final int? assetWaitSince;

  /// When the item last started its week afresh (epoch ms): the person's Retry, or the share going
  /// on after a hold of its landing folder. The 7-day prompt counts from here when set, else from
  /// the share's confirmation (design A27). Null until then.
  final int? retriedAt;
  const ImportItemRow({
    required this.id,
    required this.batchId,
    this.groupId,
    required this.part,
    required this.stagedName,
    required this.displayName,
    required this.mediaType,
    required this.size,
    this.blake3,
    required this.state,
    this.reason,
    this.uploadKey,
    this.uploadPath,
    required this.createKey,
    this.createKeyRename,
    required this.addKey,
    this.fileId,
    this.assetId,
    required this.albumAdded,
    required this.attempts,
    this.nextAttemptAt,
    this.keyReplaced,
    this.createParent,
    required this.blobMisses,
    this.assetWaitSince,
    this.retriedAt,
  });
  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    map['id'] = Variable<String>(id);
    map['batch_id'] = Variable<String>(batchId);
    if (!nullToAbsent || groupId != null) {
      map['group_id'] = Variable<String>(groupId);
    }
    map['part'] = Variable<String>(part);
    map['staged_name'] = Variable<String>(stagedName);
    map['display_name'] = Variable<String>(displayName);
    map['media_type'] = Variable<String>(mediaType);
    map['size'] = Variable<int>(size);
    if (!nullToAbsent || blake3 != null) {
      map['blake3'] = Variable<String>(blake3);
    }
    map['state'] = Variable<String>(state);
    if (!nullToAbsent || reason != null) {
      map['reason'] = Variable<String>(reason);
    }
    if (!nullToAbsent || uploadKey != null) {
      map['upload_key'] = Variable<String>(uploadKey);
    }
    if (!nullToAbsent || uploadPath != null) {
      map['upload_path'] = Variable<String>(uploadPath);
    }
    map['create_key'] = Variable<String>(createKey);
    if (!nullToAbsent || createKeyRename != null) {
      map['create_key_rename'] = Variable<String>(createKeyRename);
    }
    map['add_key'] = Variable<String>(addKey);
    if (!nullToAbsent || fileId != null) {
      map['file_id'] = Variable<String>(fileId);
    }
    if (!nullToAbsent || assetId != null) {
      map['asset_id'] = Variable<String>(assetId);
    }
    map['album_added'] = Variable<bool>(albumAdded);
    map['attempts'] = Variable<int>(attempts);
    if (!nullToAbsent || nextAttemptAt != null) {
      map['next_attempt_at'] = Variable<int>(nextAttemptAt);
    }
    if (!nullToAbsent || keyReplaced != null) {
      map['key_replaced'] = Variable<String>(keyReplaced);
    }
    if (!nullToAbsent || createParent != null) {
      map['create_parent'] = Variable<String>(createParent);
    }
    map['blob_misses'] = Variable<int>(blobMisses);
    if (!nullToAbsent || assetWaitSince != null) {
      map['asset_wait_since'] = Variable<int>(assetWaitSince);
    }
    if (!nullToAbsent || retriedAt != null) {
      map['retried_at'] = Variable<int>(retriedAt);
    }
    return map;
  }

  ImportItemsCompanion toCompanion(bool nullToAbsent) {
    return ImportItemsCompanion(
      id: Value(id),
      batchId: Value(batchId),
      groupId: groupId == null && nullToAbsent
          ? const Value.absent()
          : Value(groupId),
      part: Value(part),
      stagedName: Value(stagedName),
      displayName: Value(displayName),
      mediaType: Value(mediaType),
      size: Value(size),
      blake3: blake3 == null && nullToAbsent
          ? const Value.absent()
          : Value(blake3),
      state: Value(state),
      reason: reason == null && nullToAbsent
          ? const Value.absent()
          : Value(reason),
      uploadKey: uploadKey == null && nullToAbsent
          ? const Value.absent()
          : Value(uploadKey),
      uploadPath: uploadPath == null && nullToAbsent
          ? const Value.absent()
          : Value(uploadPath),
      createKey: Value(createKey),
      createKeyRename: createKeyRename == null && nullToAbsent
          ? const Value.absent()
          : Value(createKeyRename),
      addKey: Value(addKey),
      fileId: fileId == null && nullToAbsent
          ? const Value.absent()
          : Value(fileId),
      assetId: assetId == null && nullToAbsent
          ? const Value.absent()
          : Value(assetId),
      albumAdded: Value(albumAdded),
      attempts: Value(attempts),
      nextAttemptAt: nextAttemptAt == null && nullToAbsent
          ? const Value.absent()
          : Value(nextAttemptAt),
      keyReplaced: keyReplaced == null && nullToAbsent
          ? const Value.absent()
          : Value(keyReplaced),
      createParent: createParent == null && nullToAbsent
          ? const Value.absent()
          : Value(createParent),
      blobMisses: Value(blobMisses),
      assetWaitSince: assetWaitSince == null && nullToAbsent
          ? const Value.absent()
          : Value(assetWaitSince),
      retriedAt: retriedAt == null && nullToAbsent
          ? const Value.absent()
          : Value(retriedAt),
    );
  }

  factory ImportItemRow.fromJson(
    Map<String, dynamic> json, {
    ValueSerializer? serializer,
  }) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return ImportItemRow(
      id: serializer.fromJson<String>(json['id']),
      batchId: serializer.fromJson<String>(json['batchId']),
      groupId: serializer.fromJson<String?>(json['groupId']),
      part: serializer.fromJson<String>(json['part']),
      stagedName: serializer.fromJson<String>(json['stagedName']),
      displayName: serializer.fromJson<String>(json['displayName']),
      mediaType: serializer.fromJson<String>(json['mediaType']),
      size: serializer.fromJson<int>(json['size']),
      blake3: serializer.fromJson<String?>(json['blake3']),
      state: serializer.fromJson<String>(json['state']),
      reason: serializer.fromJson<String?>(json['reason']),
      uploadKey: serializer.fromJson<String?>(json['uploadKey']),
      uploadPath: serializer.fromJson<String?>(json['uploadPath']),
      createKey: serializer.fromJson<String>(json['createKey']),
      createKeyRename: serializer.fromJson<String?>(json['createKeyRename']),
      addKey: serializer.fromJson<String>(json['addKey']),
      fileId: serializer.fromJson<String?>(json['fileId']),
      assetId: serializer.fromJson<String?>(json['assetId']),
      albumAdded: serializer.fromJson<bool>(json['albumAdded']),
      attempts: serializer.fromJson<int>(json['attempts']),
      nextAttemptAt: serializer.fromJson<int?>(json['nextAttemptAt']),
      keyReplaced: serializer.fromJson<String?>(json['keyReplaced']),
      createParent: serializer.fromJson<String?>(json['createParent']),
      blobMisses: serializer.fromJson<int>(json['blobMisses']),
      assetWaitSince: serializer.fromJson<int?>(json['assetWaitSince']),
      retriedAt: serializer.fromJson<int?>(json['retriedAt']),
    );
  }
  @override
  Map<String, dynamic> toJson({ValueSerializer? serializer}) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return <String, dynamic>{
      'id': serializer.toJson<String>(id),
      'batchId': serializer.toJson<String>(batchId),
      'groupId': serializer.toJson<String?>(groupId),
      'part': serializer.toJson<String>(part),
      'stagedName': serializer.toJson<String>(stagedName),
      'displayName': serializer.toJson<String>(displayName),
      'mediaType': serializer.toJson<String>(mediaType),
      'size': serializer.toJson<int>(size),
      'blake3': serializer.toJson<String?>(blake3),
      'state': serializer.toJson<String>(state),
      'reason': serializer.toJson<String?>(reason),
      'uploadKey': serializer.toJson<String?>(uploadKey),
      'uploadPath': serializer.toJson<String?>(uploadPath),
      'createKey': serializer.toJson<String>(createKey),
      'createKeyRename': serializer.toJson<String?>(createKeyRename),
      'addKey': serializer.toJson<String>(addKey),
      'fileId': serializer.toJson<String?>(fileId),
      'assetId': serializer.toJson<String?>(assetId),
      'albumAdded': serializer.toJson<bool>(albumAdded),
      'attempts': serializer.toJson<int>(attempts),
      'nextAttemptAt': serializer.toJson<int?>(nextAttemptAt),
      'keyReplaced': serializer.toJson<String?>(keyReplaced),
      'createParent': serializer.toJson<String?>(createParent),
      'blobMisses': serializer.toJson<int>(blobMisses),
      'assetWaitSince': serializer.toJson<int?>(assetWaitSince),
      'retriedAt': serializer.toJson<int?>(retriedAt),
    };
  }

  ImportItemRow copyWith({
    String? id,
    String? batchId,
    Value<String?> groupId = const Value.absent(),
    String? part,
    String? stagedName,
    String? displayName,
    String? mediaType,
    int? size,
    Value<String?> blake3 = const Value.absent(),
    String? state,
    Value<String?> reason = const Value.absent(),
    Value<String?> uploadKey = const Value.absent(),
    Value<String?> uploadPath = const Value.absent(),
    String? createKey,
    Value<String?> createKeyRename = const Value.absent(),
    String? addKey,
    Value<String?> fileId = const Value.absent(),
    Value<String?> assetId = const Value.absent(),
    bool? albumAdded,
    int? attempts,
    Value<int?> nextAttemptAt = const Value.absent(),
    Value<String?> keyReplaced = const Value.absent(),
    Value<String?> createParent = const Value.absent(),
    int? blobMisses,
    Value<int?> assetWaitSince = const Value.absent(),
    Value<int?> retriedAt = const Value.absent(),
  }) => ImportItemRow(
    id: id ?? this.id,
    batchId: batchId ?? this.batchId,
    groupId: groupId.present ? groupId.value : this.groupId,
    part: part ?? this.part,
    stagedName: stagedName ?? this.stagedName,
    displayName: displayName ?? this.displayName,
    mediaType: mediaType ?? this.mediaType,
    size: size ?? this.size,
    blake3: blake3.present ? blake3.value : this.blake3,
    state: state ?? this.state,
    reason: reason.present ? reason.value : this.reason,
    uploadKey: uploadKey.present ? uploadKey.value : this.uploadKey,
    uploadPath: uploadPath.present ? uploadPath.value : this.uploadPath,
    createKey: createKey ?? this.createKey,
    createKeyRename: createKeyRename.present
        ? createKeyRename.value
        : this.createKeyRename,
    addKey: addKey ?? this.addKey,
    fileId: fileId.present ? fileId.value : this.fileId,
    assetId: assetId.present ? assetId.value : this.assetId,
    albumAdded: albumAdded ?? this.albumAdded,
    attempts: attempts ?? this.attempts,
    nextAttemptAt: nextAttemptAt.present
        ? nextAttemptAt.value
        : this.nextAttemptAt,
    keyReplaced: keyReplaced.present ? keyReplaced.value : this.keyReplaced,
    createParent: createParent.present ? createParent.value : this.createParent,
    blobMisses: blobMisses ?? this.blobMisses,
    assetWaitSince: assetWaitSince.present
        ? assetWaitSince.value
        : this.assetWaitSince,
    retriedAt: retriedAt.present ? retriedAt.value : this.retriedAt,
  );
  ImportItemRow copyWithCompanion(ImportItemsCompanion data) {
    return ImportItemRow(
      id: data.id.present ? data.id.value : this.id,
      batchId: data.batchId.present ? data.batchId.value : this.batchId,
      groupId: data.groupId.present ? data.groupId.value : this.groupId,
      part: data.part.present ? data.part.value : this.part,
      stagedName: data.stagedName.present
          ? data.stagedName.value
          : this.stagedName,
      displayName: data.displayName.present
          ? data.displayName.value
          : this.displayName,
      mediaType: data.mediaType.present ? data.mediaType.value : this.mediaType,
      size: data.size.present ? data.size.value : this.size,
      blake3: data.blake3.present ? data.blake3.value : this.blake3,
      state: data.state.present ? data.state.value : this.state,
      reason: data.reason.present ? data.reason.value : this.reason,
      uploadKey: data.uploadKey.present ? data.uploadKey.value : this.uploadKey,
      uploadPath: data.uploadPath.present
          ? data.uploadPath.value
          : this.uploadPath,
      createKey: data.createKey.present ? data.createKey.value : this.createKey,
      createKeyRename: data.createKeyRename.present
          ? data.createKeyRename.value
          : this.createKeyRename,
      addKey: data.addKey.present ? data.addKey.value : this.addKey,
      fileId: data.fileId.present ? data.fileId.value : this.fileId,
      assetId: data.assetId.present ? data.assetId.value : this.assetId,
      albumAdded: data.albumAdded.present
          ? data.albumAdded.value
          : this.albumAdded,
      attempts: data.attempts.present ? data.attempts.value : this.attempts,
      nextAttemptAt: data.nextAttemptAt.present
          ? data.nextAttemptAt.value
          : this.nextAttemptAt,
      keyReplaced: data.keyReplaced.present
          ? data.keyReplaced.value
          : this.keyReplaced,
      createParent: data.createParent.present
          ? data.createParent.value
          : this.createParent,
      blobMisses: data.blobMisses.present
          ? data.blobMisses.value
          : this.blobMisses,
      assetWaitSince: data.assetWaitSince.present
          ? data.assetWaitSince.value
          : this.assetWaitSince,
      retriedAt: data.retriedAt.present ? data.retriedAt.value : this.retriedAt,
    );
  }

  @override
  String toString() {
    return (StringBuffer('ImportItemRow(')
          ..write('id: $id, ')
          ..write('batchId: $batchId, ')
          ..write('groupId: $groupId, ')
          ..write('part: $part, ')
          ..write('stagedName: $stagedName, ')
          ..write('displayName: $displayName, ')
          ..write('mediaType: $mediaType, ')
          ..write('size: $size, ')
          ..write('blake3: $blake3, ')
          ..write('state: $state, ')
          ..write('reason: $reason, ')
          ..write('uploadKey: $uploadKey, ')
          ..write('uploadPath: $uploadPath, ')
          ..write('createKey: $createKey, ')
          ..write('createKeyRename: $createKeyRename, ')
          ..write('addKey: $addKey, ')
          ..write('fileId: $fileId, ')
          ..write('assetId: $assetId, ')
          ..write('albumAdded: $albumAdded, ')
          ..write('attempts: $attempts, ')
          ..write('nextAttemptAt: $nextAttemptAt, ')
          ..write('keyReplaced: $keyReplaced, ')
          ..write('createParent: $createParent, ')
          ..write('blobMisses: $blobMisses, ')
          ..write('assetWaitSince: $assetWaitSince, ')
          ..write('retriedAt: $retriedAt')
          ..write(')'))
        .toString();
  }

  @override
  int get hashCode => Object.hashAll([
    id,
    batchId,
    groupId,
    part,
    stagedName,
    displayName,
    mediaType,
    size,
    blake3,
    state,
    reason,
    uploadKey,
    uploadPath,
    createKey,
    createKeyRename,
    addKey,
    fileId,
    assetId,
    albumAdded,
    attempts,
    nextAttemptAt,
    keyReplaced,
    createParent,
    blobMisses,
    assetWaitSince,
    retriedAt,
  ]);
  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      (other is ImportItemRow &&
          other.id == this.id &&
          other.batchId == this.batchId &&
          other.groupId == this.groupId &&
          other.part == this.part &&
          other.stagedName == this.stagedName &&
          other.displayName == this.displayName &&
          other.mediaType == this.mediaType &&
          other.size == this.size &&
          other.blake3 == this.blake3 &&
          other.state == this.state &&
          other.reason == this.reason &&
          other.uploadKey == this.uploadKey &&
          other.uploadPath == this.uploadPath &&
          other.createKey == this.createKey &&
          other.createKeyRename == this.createKeyRename &&
          other.addKey == this.addKey &&
          other.fileId == this.fileId &&
          other.assetId == this.assetId &&
          other.albumAdded == this.albumAdded &&
          other.attempts == this.attempts &&
          other.nextAttemptAt == this.nextAttemptAt &&
          other.keyReplaced == this.keyReplaced &&
          other.createParent == this.createParent &&
          other.blobMisses == this.blobMisses &&
          other.assetWaitSince == this.assetWaitSince &&
          other.retriedAt == this.retriedAt);
}

class ImportItemsCompanion extends UpdateCompanion<ImportItemRow> {
  final Value<String> id;
  final Value<String> batchId;
  final Value<String?> groupId;
  final Value<String> part;
  final Value<String> stagedName;
  final Value<String> displayName;
  final Value<String> mediaType;
  final Value<int> size;
  final Value<String?> blake3;
  final Value<String> state;
  final Value<String?> reason;
  final Value<String?> uploadKey;
  final Value<String?> uploadPath;
  final Value<String> createKey;
  final Value<String?> createKeyRename;
  final Value<String> addKey;
  final Value<String?> fileId;
  final Value<String?> assetId;
  final Value<bool> albumAdded;
  final Value<int> attempts;
  final Value<int?> nextAttemptAt;
  final Value<String?> keyReplaced;
  final Value<String?> createParent;
  final Value<int> blobMisses;
  final Value<int?> assetWaitSince;
  final Value<int?> retriedAt;
  final Value<int> rowid;
  const ImportItemsCompanion({
    this.id = const Value.absent(),
    this.batchId = const Value.absent(),
    this.groupId = const Value.absent(),
    this.part = const Value.absent(),
    this.stagedName = const Value.absent(),
    this.displayName = const Value.absent(),
    this.mediaType = const Value.absent(),
    this.size = const Value.absent(),
    this.blake3 = const Value.absent(),
    this.state = const Value.absent(),
    this.reason = const Value.absent(),
    this.uploadKey = const Value.absent(),
    this.uploadPath = const Value.absent(),
    this.createKey = const Value.absent(),
    this.createKeyRename = const Value.absent(),
    this.addKey = const Value.absent(),
    this.fileId = const Value.absent(),
    this.assetId = const Value.absent(),
    this.albumAdded = const Value.absent(),
    this.attempts = const Value.absent(),
    this.nextAttemptAt = const Value.absent(),
    this.keyReplaced = const Value.absent(),
    this.createParent = const Value.absent(),
    this.blobMisses = const Value.absent(),
    this.assetWaitSince = const Value.absent(),
    this.retriedAt = const Value.absent(),
    this.rowid = const Value.absent(),
  });
  ImportItemsCompanion.insert({
    required String id,
    required String batchId,
    this.groupId = const Value.absent(),
    required String part,
    required String stagedName,
    required String displayName,
    required String mediaType,
    required int size,
    this.blake3 = const Value.absent(),
    this.state = const Value.absent(),
    this.reason = const Value.absent(),
    this.uploadKey = const Value.absent(),
    this.uploadPath = const Value.absent(),
    required String createKey,
    this.createKeyRename = const Value.absent(),
    required String addKey,
    this.fileId = const Value.absent(),
    this.assetId = const Value.absent(),
    this.albumAdded = const Value.absent(),
    this.attempts = const Value.absent(),
    this.nextAttemptAt = const Value.absent(),
    this.keyReplaced = const Value.absent(),
    this.createParent = const Value.absent(),
    this.blobMisses = const Value.absent(),
    this.assetWaitSince = const Value.absent(),
    this.retriedAt = const Value.absent(),
    this.rowid = const Value.absent(),
  }) : id = Value(id),
       batchId = Value(batchId),
       part = Value(part),
       stagedName = Value(stagedName),
       displayName = Value(displayName),
       mediaType = Value(mediaType),
       size = Value(size),
       createKey = Value(createKey),
       addKey = Value(addKey);
  static Insertable<ImportItemRow> custom({
    Expression<String>? id,
    Expression<String>? batchId,
    Expression<String>? groupId,
    Expression<String>? part,
    Expression<String>? stagedName,
    Expression<String>? displayName,
    Expression<String>? mediaType,
    Expression<int>? size,
    Expression<String>? blake3,
    Expression<String>? state,
    Expression<String>? reason,
    Expression<String>? uploadKey,
    Expression<String>? uploadPath,
    Expression<String>? createKey,
    Expression<String>? createKeyRename,
    Expression<String>? addKey,
    Expression<String>? fileId,
    Expression<String>? assetId,
    Expression<bool>? albumAdded,
    Expression<int>? attempts,
    Expression<int>? nextAttemptAt,
    Expression<String>? keyReplaced,
    Expression<String>? createParent,
    Expression<int>? blobMisses,
    Expression<int>? assetWaitSince,
    Expression<int>? retriedAt,
    Expression<int>? rowid,
  }) {
    return RawValuesInsertable({
      if (id != null) 'id': id,
      if (batchId != null) 'batch_id': batchId,
      if (groupId != null) 'group_id': groupId,
      if (part != null) 'part': part,
      if (stagedName != null) 'staged_name': stagedName,
      if (displayName != null) 'display_name': displayName,
      if (mediaType != null) 'media_type': mediaType,
      if (size != null) 'size': size,
      if (blake3 != null) 'blake3': blake3,
      if (state != null) 'state': state,
      if (reason != null) 'reason': reason,
      if (uploadKey != null) 'upload_key': uploadKey,
      if (uploadPath != null) 'upload_path': uploadPath,
      if (createKey != null) 'create_key': createKey,
      if (createKeyRename != null) 'create_key_rename': createKeyRename,
      if (addKey != null) 'add_key': addKey,
      if (fileId != null) 'file_id': fileId,
      if (assetId != null) 'asset_id': assetId,
      if (albumAdded != null) 'album_added': albumAdded,
      if (attempts != null) 'attempts': attempts,
      if (nextAttemptAt != null) 'next_attempt_at': nextAttemptAt,
      if (keyReplaced != null) 'key_replaced': keyReplaced,
      if (createParent != null) 'create_parent': createParent,
      if (blobMisses != null) 'blob_misses': blobMisses,
      if (assetWaitSince != null) 'asset_wait_since': assetWaitSince,
      if (retriedAt != null) 'retried_at': retriedAt,
      if (rowid != null) 'rowid': rowid,
    });
  }

  ImportItemsCompanion copyWith({
    Value<String>? id,
    Value<String>? batchId,
    Value<String?>? groupId,
    Value<String>? part,
    Value<String>? stagedName,
    Value<String>? displayName,
    Value<String>? mediaType,
    Value<int>? size,
    Value<String?>? blake3,
    Value<String>? state,
    Value<String?>? reason,
    Value<String?>? uploadKey,
    Value<String?>? uploadPath,
    Value<String>? createKey,
    Value<String?>? createKeyRename,
    Value<String>? addKey,
    Value<String?>? fileId,
    Value<String?>? assetId,
    Value<bool>? albumAdded,
    Value<int>? attempts,
    Value<int?>? nextAttemptAt,
    Value<String?>? keyReplaced,
    Value<String?>? createParent,
    Value<int>? blobMisses,
    Value<int?>? assetWaitSince,
    Value<int?>? retriedAt,
    Value<int>? rowid,
  }) {
    return ImportItemsCompanion(
      id: id ?? this.id,
      batchId: batchId ?? this.batchId,
      groupId: groupId ?? this.groupId,
      part: part ?? this.part,
      stagedName: stagedName ?? this.stagedName,
      displayName: displayName ?? this.displayName,
      mediaType: mediaType ?? this.mediaType,
      size: size ?? this.size,
      blake3: blake3 ?? this.blake3,
      state: state ?? this.state,
      reason: reason ?? this.reason,
      uploadKey: uploadKey ?? this.uploadKey,
      uploadPath: uploadPath ?? this.uploadPath,
      createKey: createKey ?? this.createKey,
      createKeyRename: createKeyRename ?? this.createKeyRename,
      addKey: addKey ?? this.addKey,
      fileId: fileId ?? this.fileId,
      assetId: assetId ?? this.assetId,
      albumAdded: albumAdded ?? this.albumAdded,
      attempts: attempts ?? this.attempts,
      nextAttemptAt: nextAttemptAt ?? this.nextAttemptAt,
      keyReplaced: keyReplaced ?? this.keyReplaced,
      createParent: createParent ?? this.createParent,
      blobMisses: blobMisses ?? this.blobMisses,
      assetWaitSince: assetWaitSince ?? this.assetWaitSince,
      retriedAt: retriedAt ?? this.retriedAt,
      rowid: rowid ?? this.rowid,
    );
  }

  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    if (id.present) {
      map['id'] = Variable<String>(id.value);
    }
    if (batchId.present) {
      map['batch_id'] = Variable<String>(batchId.value);
    }
    if (groupId.present) {
      map['group_id'] = Variable<String>(groupId.value);
    }
    if (part.present) {
      map['part'] = Variable<String>(part.value);
    }
    if (stagedName.present) {
      map['staged_name'] = Variable<String>(stagedName.value);
    }
    if (displayName.present) {
      map['display_name'] = Variable<String>(displayName.value);
    }
    if (mediaType.present) {
      map['media_type'] = Variable<String>(mediaType.value);
    }
    if (size.present) {
      map['size'] = Variable<int>(size.value);
    }
    if (blake3.present) {
      map['blake3'] = Variable<String>(blake3.value);
    }
    if (state.present) {
      map['state'] = Variable<String>(state.value);
    }
    if (reason.present) {
      map['reason'] = Variable<String>(reason.value);
    }
    if (uploadKey.present) {
      map['upload_key'] = Variable<String>(uploadKey.value);
    }
    if (uploadPath.present) {
      map['upload_path'] = Variable<String>(uploadPath.value);
    }
    if (createKey.present) {
      map['create_key'] = Variable<String>(createKey.value);
    }
    if (createKeyRename.present) {
      map['create_key_rename'] = Variable<String>(createKeyRename.value);
    }
    if (addKey.present) {
      map['add_key'] = Variable<String>(addKey.value);
    }
    if (fileId.present) {
      map['file_id'] = Variable<String>(fileId.value);
    }
    if (assetId.present) {
      map['asset_id'] = Variable<String>(assetId.value);
    }
    if (albumAdded.present) {
      map['album_added'] = Variable<bool>(albumAdded.value);
    }
    if (attempts.present) {
      map['attempts'] = Variable<int>(attempts.value);
    }
    if (nextAttemptAt.present) {
      map['next_attempt_at'] = Variable<int>(nextAttemptAt.value);
    }
    if (keyReplaced.present) {
      map['key_replaced'] = Variable<String>(keyReplaced.value);
    }
    if (createParent.present) {
      map['create_parent'] = Variable<String>(createParent.value);
    }
    if (blobMisses.present) {
      map['blob_misses'] = Variable<int>(blobMisses.value);
    }
    if (assetWaitSince.present) {
      map['asset_wait_since'] = Variable<int>(assetWaitSince.value);
    }
    if (retriedAt.present) {
      map['retried_at'] = Variable<int>(retriedAt.value);
    }
    if (rowid.present) {
      map['rowid'] = Variable<int>(rowid.value);
    }
    return map;
  }

  @override
  String toString() {
    return (StringBuffer('ImportItemsCompanion(')
          ..write('id: $id, ')
          ..write('batchId: $batchId, ')
          ..write('groupId: $groupId, ')
          ..write('part: $part, ')
          ..write('stagedName: $stagedName, ')
          ..write('displayName: $displayName, ')
          ..write('mediaType: $mediaType, ')
          ..write('size: $size, ')
          ..write('blake3: $blake3, ')
          ..write('state: $state, ')
          ..write('reason: $reason, ')
          ..write('uploadKey: $uploadKey, ')
          ..write('uploadPath: $uploadPath, ')
          ..write('createKey: $createKey, ')
          ..write('createKeyRename: $createKeyRename, ')
          ..write('addKey: $addKey, ')
          ..write('fileId: $fileId, ')
          ..write('assetId: $assetId, ')
          ..write('albumAdded: $albumAdded, ')
          ..write('attempts: $attempts, ')
          ..write('nextAttemptAt: $nextAttemptAt, ')
          ..write('keyReplaced: $keyReplaced, ')
          ..write('createParent: $createParent, ')
          ..write('blobMisses: $blobMisses, ')
          ..write('assetWaitSince: $assetWaitSince, ')
          ..write('retriedAt: $retriedAt, ')
          ..write('rowid: $rowid')
          ..write(')'))
        .toString();
  }
}

class $LandingFoldersTable extends LandingFolders
    with TableInfo<$LandingFoldersTable, LandingFolderRow> {
  @override
  final GeneratedDatabase attachedDatabase;
  final String? _alias;
  $LandingFoldersTable(this.attachedDatabase, [this._alias]);
  static const VerificationMeta _idMeta = const VerificationMeta('id');
  @override
  late final GeneratedColumn<int> id = GeneratedColumn<int>(
    'id',
    aliasedName,
    false,
    hasAutoIncrement: true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
    defaultConstraints: GeneratedColumn.constraintIsAlways(
      'PRIMARY KEY AUTOINCREMENT',
    ),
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
  static const VerificationMeta _householdIdMeta = const VerificationMeta(
    'householdId',
  );
  @override
  late final GeneratedColumn<String> householdId = GeneratedColumn<String>(
    'household_id',
    aliasedName,
    false,
    type: DriftSqlType.string,
    requiredDuringInsert: true,
  );
  static const VerificationMeta _folderIdMeta = const VerificationMeta(
    'folderId',
  );
  @override
  late final GeneratedColumn<String> folderId = GeneratedColumn<String>(
    'folder_id',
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
  static const VerificationMeta _verifiedAtMeta = const VerificationMeta(
    'verifiedAt',
  );
  @override
  late final GeneratedColumn<int> verifiedAt = GeneratedColumn<int>(
    'verified_at',
    aliasedName,
    true,
    type: DriftSqlType.int,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _audienceSeenMeta = const VerificationMeta(
    'audienceSeen',
  );
  @override
  late final GeneratedColumn<String> audienceSeen = GeneratedColumn<String>(
    'audience_seen',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _audienceAckMeta = const VerificationMeta(
    'audienceAck',
  );
  @override
  late final GeneratedColumn<String> audienceAck = GeneratedColumn<String>(
    'audience_ack',
    aliasedName,
    true,
    type: DriftSqlType.string,
    requiredDuringInsert: false,
  );
  static const VerificationMeta _audienceAckAtMeta = const VerificationMeta(
    'audienceAckAt',
  );
  @override
  late final GeneratedColumn<int> audienceAckAt = GeneratedColumn<int>(
    'audience_ack_at',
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
    householdId,
    folderId,
    name,
    createdAt,
    verifiedAt,
    audienceSeen,
    audienceAck,
    audienceAckAt,
  ];
  @override
  String get aliasedName => _alias ?? actualTableName;
  @override
  String get actualTableName => $name;
  static const String $name = 'landing_folder';
  @override
  VerificationContext validateIntegrity(
    Insertable<LandingFolderRow> instance, {
    bool isInserting = false,
  }) {
    final context = VerificationContext();
    final data = instance.toColumns(true);
    if (data.containsKey('id')) {
      context.handle(_idMeta, id.isAcceptableOrUnknown(data['id']!, _idMeta));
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
    if (data.containsKey('household_id')) {
      context.handle(
        _householdIdMeta,
        householdId.isAcceptableOrUnknown(
          data['household_id']!,
          _householdIdMeta,
        ),
      );
    } else if (isInserting) {
      context.missing(_householdIdMeta);
    }
    if (data.containsKey('folder_id')) {
      context.handle(
        _folderIdMeta,
        folderId.isAcceptableOrUnknown(data['folder_id']!, _folderIdMeta),
      );
    } else if (isInserting) {
      context.missing(_folderIdMeta);
    }
    if (data.containsKey('name')) {
      context.handle(
        _nameMeta,
        name.isAcceptableOrUnknown(data['name']!, _nameMeta),
      );
    } else if (isInserting) {
      context.missing(_nameMeta);
    }
    if (data.containsKey('created_at')) {
      context.handle(
        _createdAtMeta,
        createdAt.isAcceptableOrUnknown(data['created_at']!, _createdAtMeta),
      );
    } else if (isInserting) {
      context.missing(_createdAtMeta);
    }
    if (data.containsKey('verified_at')) {
      context.handle(
        _verifiedAtMeta,
        verifiedAt.isAcceptableOrUnknown(data['verified_at']!, _verifiedAtMeta),
      );
    }
    if (data.containsKey('audience_seen')) {
      context.handle(
        _audienceSeenMeta,
        audienceSeen.isAcceptableOrUnknown(
          data['audience_seen']!,
          _audienceSeenMeta,
        ),
      );
    }
    if (data.containsKey('audience_ack')) {
      context.handle(
        _audienceAckMeta,
        audienceAck.isAcceptableOrUnknown(
          data['audience_ack']!,
          _audienceAckMeta,
        ),
      );
    }
    if (data.containsKey('audience_ack_at')) {
      context.handle(
        _audienceAckAtMeta,
        audienceAckAt.isAcceptableOrUnknown(
          data['audience_ack_at']!,
          _audienceAckAtMeta,
        ),
      );
    }
    return context;
  }

  @override
  Set<GeneratedColumn> get $primaryKey => {id};
  @override
  List<Set<GeneratedColumn>> get uniqueKeys => [
    {server, account, householdId},
  ];
  @override
  LandingFolderRow map(Map<String, dynamic> data, {String? tablePrefix}) {
    final effectivePrefix = tablePrefix != null ? '$tablePrefix.' : '';
    return LandingFolderRow(
      id: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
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
      householdId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}household_id'],
      )!,
      folderId: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}folder_id'],
      )!,
      name: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}name'],
      )!,
      createdAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}created_at'],
      )!,
      verifiedAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}verified_at'],
      ),
      audienceSeen: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}audience_seen'],
      ),
      audienceAck: attachedDatabase.typeMapping.read(
        DriftSqlType.string,
        data['${effectivePrefix}audience_ack'],
      ),
      audienceAckAt: attachedDatabase.typeMapping.read(
        DriftSqlType.int,
        data['${effectivePrefix}audience_ack_at'],
      ),
    );
  }

  @override
  $LandingFoldersTable createAlias(String alias) {
    return $LandingFoldersTable(attachedDatabase, alias);
  }
}

class LandingFolderRow extends DataClass
    implements Insertable<LandingFolderRow> {
  /// Row id; at most one row per account and household exists.
  final int id;

  /// The server the account signed in to.
  final String server;

  /// The account's id on [server].
  final String account;

  /// The household whose home space holds the folder.
  final String householdId;

  /// `stube:files:folder:<uuid>` of the folder.
  final String folderId;

  /// The name the app gave the folder.
  final String name;

  /// When the app created it.
  final int createdAt;

  /// When the folder was last verified at execution time.
  final int? verifiedAt;

  /// What the last check of the folder found shared (a hash of the shares and links on the
  /// folder and its ancestors, no names), written when it held a batch for `folder_shared`.
  /// What "Import anyway" acknowledges is exactly this. Null: nothing found shared.
  final String? audienceSeen;

  /// The hash the person acknowledged with "Import anyway"; a later check passes while the folder
  /// is this one and what it finds is exactly this. Null: nothing acknowledged.
  final String? audienceAck;

  /// When [audienceAck] was written (milliseconds since the Unix epoch).
  final int? audienceAckAt;
  const LandingFolderRow({
    required this.id,
    required this.server,
    required this.account,
    required this.householdId,
    required this.folderId,
    required this.name,
    required this.createdAt,
    this.verifiedAt,
    this.audienceSeen,
    this.audienceAck,
    this.audienceAckAt,
  });
  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    map['id'] = Variable<int>(id);
    map['server'] = Variable<String>(server);
    map['account'] = Variable<String>(account);
    map['household_id'] = Variable<String>(householdId);
    map['folder_id'] = Variable<String>(folderId);
    map['name'] = Variable<String>(name);
    map['created_at'] = Variable<int>(createdAt);
    if (!nullToAbsent || verifiedAt != null) {
      map['verified_at'] = Variable<int>(verifiedAt);
    }
    if (!nullToAbsent || audienceSeen != null) {
      map['audience_seen'] = Variable<String>(audienceSeen);
    }
    if (!nullToAbsent || audienceAck != null) {
      map['audience_ack'] = Variable<String>(audienceAck);
    }
    if (!nullToAbsent || audienceAckAt != null) {
      map['audience_ack_at'] = Variable<int>(audienceAckAt);
    }
    return map;
  }

  LandingFoldersCompanion toCompanion(bool nullToAbsent) {
    return LandingFoldersCompanion(
      id: Value(id),
      server: Value(server),
      account: Value(account),
      householdId: Value(householdId),
      folderId: Value(folderId),
      name: Value(name),
      createdAt: Value(createdAt),
      verifiedAt: verifiedAt == null && nullToAbsent
          ? const Value.absent()
          : Value(verifiedAt),
      audienceSeen: audienceSeen == null && nullToAbsent
          ? const Value.absent()
          : Value(audienceSeen),
      audienceAck: audienceAck == null && nullToAbsent
          ? const Value.absent()
          : Value(audienceAck),
      audienceAckAt: audienceAckAt == null && nullToAbsent
          ? const Value.absent()
          : Value(audienceAckAt),
    );
  }

  factory LandingFolderRow.fromJson(
    Map<String, dynamic> json, {
    ValueSerializer? serializer,
  }) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return LandingFolderRow(
      id: serializer.fromJson<int>(json['id']),
      server: serializer.fromJson<String>(json['server']),
      account: serializer.fromJson<String>(json['account']),
      householdId: serializer.fromJson<String>(json['householdId']),
      folderId: serializer.fromJson<String>(json['folderId']),
      name: serializer.fromJson<String>(json['name']),
      createdAt: serializer.fromJson<int>(json['createdAt']),
      verifiedAt: serializer.fromJson<int?>(json['verifiedAt']),
      audienceSeen: serializer.fromJson<String?>(json['audienceSeen']),
      audienceAck: serializer.fromJson<String?>(json['audienceAck']),
      audienceAckAt: serializer.fromJson<int?>(json['audienceAckAt']),
    );
  }
  @override
  Map<String, dynamic> toJson({ValueSerializer? serializer}) {
    serializer ??= driftRuntimeOptions.defaultSerializer;
    return <String, dynamic>{
      'id': serializer.toJson<int>(id),
      'server': serializer.toJson<String>(server),
      'account': serializer.toJson<String>(account),
      'householdId': serializer.toJson<String>(householdId),
      'folderId': serializer.toJson<String>(folderId),
      'name': serializer.toJson<String>(name),
      'createdAt': serializer.toJson<int>(createdAt),
      'verifiedAt': serializer.toJson<int?>(verifiedAt),
      'audienceSeen': serializer.toJson<String?>(audienceSeen),
      'audienceAck': serializer.toJson<String?>(audienceAck),
      'audienceAckAt': serializer.toJson<int?>(audienceAckAt),
    };
  }

  LandingFolderRow copyWith({
    int? id,
    String? server,
    String? account,
    String? householdId,
    String? folderId,
    String? name,
    int? createdAt,
    Value<int?> verifiedAt = const Value.absent(),
    Value<String?> audienceSeen = const Value.absent(),
    Value<String?> audienceAck = const Value.absent(),
    Value<int?> audienceAckAt = const Value.absent(),
  }) => LandingFolderRow(
    id: id ?? this.id,
    server: server ?? this.server,
    account: account ?? this.account,
    householdId: householdId ?? this.householdId,
    folderId: folderId ?? this.folderId,
    name: name ?? this.name,
    createdAt: createdAt ?? this.createdAt,
    verifiedAt: verifiedAt.present ? verifiedAt.value : this.verifiedAt,
    audienceSeen: audienceSeen.present ? audienceSeen.value : this.audienceSeen,
    audienceAck: audienceAck.present ? audienceAck.value : this.audienceAck,
    audienceAckAt: audienceAckAt.present
        ? audienceAckAt.value
        : this.audienceAckAt,
  );
  LandingFolderRow copyWithCompanion(LandingFoldersCompanion data) {
    return LandingFolderRow(
      id: data.id.present ? data.id.value : this.id,
      server: data.server.present ? data.server.value : this.server,
      account: data.account.present ? data.account.value : this.account,
      householdId: data.householdId.present
          ? data.householdId.value
          : this.householdId,
      folderId: data.folderId.present ? data.folderId.value : this.folderId,
      name: data.name.present ? data.name.value : this.name,
      createdAt: data.createdAt.present ? data.createdAt.value : this.createdAt,
      verifiedAt: data.verifiedAt.present
          ? data.verifiedAt.value
          : this.verifiedAt,
      audienceSeen: data.audienceSeen.present
          ? data.audienceSeen.value
          : this.audienceSeen,
      audienceAck: data.audienceAck.present
          ? data.audienceAck.value
          : this.audienceAck,
      audienceAckAt: data.audienceAckAt.present
          ? data.audienceAckAt.value
          : this.audienceAckAt,
    );
  }

  @override
  String toString() {
    return (StringBuffer('LandingFolderRow(')
          ..write('id: $id, ')
          ..write('server: $server, ')
          ..write('account: $account, ')
          ..write('householdId: $householdId, ')
          ..write('folderId: $folderId, ')
          ..write('name: $name, ')
          ..write('createdAt: $createdAt, ')
          ..write('verifiedAt: $verifiedAt, ')
          ..write('audienceSeen: $audienceSeen, ')
          ..write('audienceAck: $audienceAck, ')
          ..write('audienceAckAt: $audienceAckAt')
          ..write(')'))
        .toString();
  }

  @override
  int get hashCode => Object.hash(
    id,
    server,
    account,
    householdId,
    folderId,
    name,
    createdAt,
    verifiedAt,
    audienceSeen,
    audienceAck,
    audienceAckAt,
  );
  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      (other is LandingFolderRow &&
          other.id == this.id &&
          other.server == this.server &&
          other.account == this.account &&
          other.householdId == this.householdId &&
          other.folderId == this.folderId &&
          other.name == this.name &&
          other.createdAt == this.createdAt &&
          other.verifiedAt == this.verifiedAt &&
          other.audienceSeen == this.audienceSeen &&
          other.audienceAck == this.audienceAck &&
          other.audienceAckAt == this.audienceAckAt);
}

class LandingFoldersCompanion extends UpdateCompanion<LandingFolderRow> {
  final Value<int> id;
  final Value<String> server;
  final Value<String> account;
  final Value<String> householdId;
  final Value<String> folderId;
  final Value<String> name;
  final Value<int> createdAt;
  final Value<int?> verifiedAt;
  final Value<String?> audienceSeen;
  final Value<String?> audienceAck;
  final Value<int?> audienceAckAt;
  const LandingFoldersCompanion({
    this.id = const Value.absent(),
    this.server = const Value.absent(),
    this.account = const Value.absent(),
    this.householdId = const Value.absent(),
    this.folderId = const Value.absent(),
    this.name = const Value.absent(),
    this.createdAt = const Value.absent(),
    this.verifiedAt = const Value.absent(),
    this.audienceSeen = const Value.absent(),
    this.audienceAck = const Value.absent(),
    this.audienceAckAt = const Value.absent(),
  });
  LandingFoldersCompanion.insert({
    this.id = const Value.absent(),
    required String server,
    required String account,
    required String householdId,
    required String folderId,
    required String name,
    required int createdAt,
    this.verifiedAt = const Value.absent(),
    this.audienceSeen = const Value.absent(),
    this.audienceAck = const Value.absent(),
    this.audienceAckAt = const Value.absent(),
  }) : server = Value(server),
       account = Value(account),
       householdId = Value(householdId),
       folderId = Value(folderId),
       name = Value(name),
       createdAt = Value(createdAt);
  static Insertable<LandingFolderRow> custom({
    Expression<int>? id,
    Expression<String>? server,
    Expression<String>? account,
    Expression<String>? householdId,
    Expression<String>? folderId,
    Expression<String>? name,
    Expression<int>? createdAt,
    Expression<int>? verifiedAt,
    Expression<String>? audienceSeen,
    Expression<String>? audienceAck,
    Expression<int>? audienceAckAt,
  }) {
    return RawValuesInsertable({
      if (id != null) 'id': id,
      if (server != null) 'server': server,
      if (account != null) 'account': account,
      if (householdId != null) 'household_id': householdId,
      if (folderId != null) 'folder_id': folderId,
      if (name != null) 'name': name,
      if (createdAt != null) 'created_at': createdAt,
      if (verifiedAt != null) 'verified_at': verifiedAt,
      if (audienceSeen != null) 'audience_seen': audienceSeen,
      if (audienceAck != null) 'audience_ack': audienceAck,
      if (audienceAckAt != null) 'audience_ack_at': audienceAckAt,
    });
  }

  LandingFoldersCompanion copyWith({
    Value<int>? id,
    Value<String>? server,
    Value<String>? account,
    Value<String>? householdId,
    Value<String>? folderId,
    Value<String>? name,
    Value<int>? createdAt,
    Value<int?>? verifiedAt,
    Value<String?>? audienceSeen,
    Value<String?>? audienceAck,
    Value<int?>? audienceAckAt,
  }) {
    return LandingFoldersCompanion(
      id: id ?? this.id,
      server: server ?? this.server,
      account: account ?? this.account,
      householdId: householdId ?? this.householdId,
      folderId: folderId ?? this.folderId,
      name: name ?? this.name,
      createdAt: createdAt ?? this.createdAt,
      verifiedAt: verifiedAt ?? this.verifiedAt,
      audienceSeen: audienceSeen ?? this.audienceSeen,
      audienceAck: audienceAck ?? this.audienceAck,
      audienceAckAt: audienceAckAt ?? this.audienceAckAt,
    );
  }

  @override
  Map<String, Expression> toColumns(bool nullToAbsent) {
    final map = <String, Expression>{};
    if (id.present) {
      map['id'] = Variable<int>(id.value);
    }
    if (server.present) {
      map['server'] = Variable<String>(server.value);
    }
    if (account.present) {
      map['account'] = Variable<String>(account.value);
    }
    if (householdId.present) {
      map['household_id'] = Variable<String>(householdId.value);
    }
    if (folderId.present) {
      map['folder_id'] = Variable<String>(folderId.value);
    }
    if (name.present) {
      map['name'] = Variable<String>(name.value);
    }
    if (createdAt.present) {
      map['created_at'] = Variable<int>(createdAt.value);
    }
    if (verifiedAt.present) {
      map['verified_at'] = Variable<int>(verifiedAt.value);
    }
    if (audienceSeen.present) {
      map['audience_seen'] = Variable<String>(audienceSeen.value);
    }
    if (audienceAck.present) {
      map['audience_ack'] = Variable<String>(audienceAck.value);
    }
    if (audienceAckAt.present) {
      map['audience_ack_at'] = Variable<int>(audienceAckAt.value);
    }
    return map;
  }

  @override
  String toString() {
    return (StringBuffer('LandingFoldersCompanion(')
          ..write('id: $id, ')
          ..write('server: $server, ')
          ..write('account: $account, ')
          ..write('householdId: $householdId, ')
          ..write('folderId: $folderId, ')
          ..write('name: $name, ')
          ..write('createdAt: $createdAt, ')
          ..write('verifiedAt: $verifiedAt, ')
          ..write('audienceSeen: $audienceSeen, ')
          ..write('audienceAck: $audienceAck, ')
          ..write('audienceAckAt: $audienceAckAt')
          ..write(')'))
        .toString();
  }
}

abstract class _$ImportDatabase extends GeneratedDatabase {
  _$ImportDatabase(QueryExecutor e) : super(e);
  $ImportDatabaseManager get managers => $ImportDatabaseManager(this);
  late final $ImportScopesTable importScopes = $ImportScopesTable(this);
  late final $ImportBatchesTable importBatches = $ImportBatchesTable(this);
  late final $ImportItemsTable importItems = $ImportItemsTable(this);
  late final $LandingFoldersTable landingFolders = $LandingFoldersTable(this);
  @override
  Iterable<TableInfo<Table, Object?>> get allTables =>
      allSchemaEntities.whereType<TableInfo<Table, Object?>>();
  @override
  List<DatabaseSchemaEntity> get allSchemaEntities => [
    importScopes,
    importBatches,
    importItems,
    landingFolders,
  ];
}

typedef $$ImportScopesTableCreateCompanionBuilder =
    ImportScopesCompanion Function({
      Value<int> id,
      required String server,
      required String account,
      Value<bool> signingOut,
      Value<int> epoch,
      Value<String?> teardownOwner,
      Value<int?> teardownLeaseAt,
    });
typedef $$ImportScopesTableUpdateCompanionBuilder =
    ImportScopesCompanion Function({
      Value<int> id,
      Value<String> server,
      Value<String> account,
      Value<bool> signingOut,
      Value<int> epoch,
      Value<String?> teardownOwner,
      Value<int?> teardownLeaseAt,
    });

class $$ImportScopesTableFilterComposer
    extends Composer<_$ImportDatabase, $ImportScopesTable> {
  $$ImportScopesTableFilterComposer({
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

  ColumnFilters<String> get server => $composableBuilder(
    column: $table.server,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get account => $composableBuilder(
    column: $table.account,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<bool> get signingOut => $composableBuilder(
    column: $table.signingOut,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get epoch => $composableBuilder(
    column: $table.epoch,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get teardownOwner => $composableBuilder(
    column: $table.teardownOwner,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get teardownLeaseAt => $composableBuilder(
    column: $table.teardownLeaseAt,
    builder: (column) => ColumnFilters(column),
  );
}

class $$ImportScopesTableOrderingComposer
    extends Composer<_$ImportDatabase, $ImportScopesTable> {
  $$ImportScopesTableOrderingComposer({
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

  ColumnOrderings<String> get server => $composableBuilder(
    column: $table.server,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get account => $composableBuilder(
    column: $table.account,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<bool> get signingOut => $composableBuilder(
    column: $table.signingOut,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get epoch => $composableBuilder(
    column: $table.epoch,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get teardownOwner => $composableBuilder(
    column: $table.teardownOwner,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get teardownLeaseAt => $composableBuilder(
    column: $table.teardownLeaseAt,
    builder: (column) => ColumnOrderings(column),
  );
}

class $$ImportScopesTableAnnotationComposer
    extends Composer<_$ImportDatabase, $ImportScopesTable> {
  $$ImportScopesTableAnnotationComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  GeneratedColumn<int> get id =>
      $composableBuilder(column: $table.id, builder: (column) => column);

  GeneratedColumn<String> get server =>
      $composableBuilder(column: $table.server, builder: (column) => column);

  GeneratedColumn<String> get account =>
      $composableBuilder(column: $table.account, builder: (column) => column);

  GeneratedColumn<bool> get signingOut => $composableBuilder(
    column: $table.signingOut,
    builder: (column) => column,
  );

  GeneratedColumn<int> get epoch =>
      $composableBuilder(column: $table.epoch, builder: (column) => column);

  GeneratedColumn<String> get teardownOwner => $composableBuilder(
    column: $table.teardownOwner,
    builder: (column) => column,
  );

  GeneratedColumn<int> get teardownLeaseAt => $composableBuilder(
    column: $table.teardownLeaseAt,
    builder: (column) => column,
  );
}

class $$ImportScopesTableTableManager
    extends
        RootTableManager<
          _$ImportDatabase,
          $ImportScopesTable,
          ImportScopeRow,
          $$ImportScopesTableFilterComposer,
          $$ImportScopesTableOrderingComposer,
          $$ImportScopesTableAnnotationComposer,
          $$ImportScopesTableCreateCompanionBuilder,
          $$ImportScopesTableUpdateCompanionBuilder,
          (
            ImportScopeRow,
            BaseReferences<
              _$ImportDatabase,
              $ImportScopesTable,
              ImportScopeRow
            >,
          ),
          ImportScopeRow,
          PrefetchHooks Function()
        > {
  $$ImportScopesTableTableManager(_$ImportDatabase db, $ImportScopesTable table)
    : super(
        TableManagerState(
          db: db,
          table: table,
          createFilteringComposer: () =>
              $$ImportScopesTableFilterComposer($db: db, $table: table),
          createOrderingComposer: () =>
              $$ImportScopesTableOrderingComposer($db: db, $table: table),
          createComputedFieldComposer: () =>
              $$ImportScopesTableAnnotationComposer($db: db, $table: table),
          updateCompanionCallback:
              ({
                Value<int> id = const Value.absent(),
                Value<String> server = const Value.absent(),
                Value<String> account = const Value.absent(),
                Value<bool> signingOut = const Value.absent(),
                Value<int> epoch = const Value.absent(),
                Value<String?> teardownOwner = const Value.absent(),
                Value<int?> teardownLeaseAt = const Value.absent(),
              }) => ImportScopesCompanion(
                id: id,
                server: server,
                account: account,
                signingOut: signingOut,
                epoch: epoch,
                teardownOwner: teardownOwner,
                teardownLeaseAt: teardownLeaseAt,
              ),
          createCompanionCallback:
              ({
                Value<int> id = const Value.absent(),
                required String server,
                required String account,
                Value<bool> signingOut = const Value.absent(),
                Value<int> epoch = const Value.absent(),
                Value<String?> teardownOwner = const Value.absent(),
                Value<int?> teardownLeaseAt = const Value.absent(),
              }) => ImportScopesCompanion.insert(
                id: id,
                server: server,
                account: account,
                signingOut: signingOut,
                epoch: epoch,
                teardownOwner: teardownOwner,
                teardownLeaseAt: teardownLeaseAt,
              ),
          withReferenceMapper: (p0) => p0
              .map(
                (e) => (
                  e.readTable<$ImportScopesTable, ImportScopeRow>(table),
                  BaseReferences<
                    _$ImportDatabase,
                    $ImportScopesTable,
                    ImportScopeRow
                  >(db, table, e),
                ),
              )
              .toList(),
          prefetchHooksCallback: null,
        ),
      );
}

typedef $$ImportScopesTableProcessedTableManager =
    ProcessedTableManager<
      _$ImportDatabase,
      $ImportScopesTable,
      ImportScopeRow,
      $$ImportScopesTableFilterComposer,
      $$ImportScopesTableOrderingComposer,
      $$ImportScopesTableAnnotationComposer,
      $$ImportScopesTableCreateCompanionBuilder,
      $$ImportScopesTableUpdateCompanionBuilder,
      (
        ImportScopeRow,
        BaseReferences<_$ImportDatabase, $ImportScopesTable, ImportScopeRow>,
      ),
      ImportScopeRow,
      PrefetchHooks Function()
    >;
typedef $$ImportBatchesTableCreateCompanionBuilder =
    ImportBatchesCompanion Function({
      required String id,
      required int createdAt,
      Value<int?> confirmedAt,
      required String server,
      required String account,
      required String householdId,
      Value<String?> albumId,
      Value<String?> albumRole,
      Value<String?> albumAck,
      Value<String?> landingFolder,
      Value<bool> cellularOk,
      Value<String> state,
      Value<String?> reason,
      Value<int?> attentionSince,
      Value<int> rowid,
    });
typedef $$ImportBatchesTableUpdateCompanionBuilder =
    ImportBatchesCompanion Function({
      Value<String> id,
      Value<int> createdAt,
      Value<int?> confirmedAt,
      Value<String> server,
      Value<String> account,
      Value<String> householdId,
      Value<String?> albumId,
      Value<String?> albumRole,
      Value<String?> albumAck,
      Value<String?> landingFolder,
      Value<bool> cellularOk,
      Value<String> state,
      Value<String?> reason,
      Value<int?> attentionSince,
      Value<int> rowid,
    });

class $$ImportBatchesTableFilterComposer
    extends Composer<_$ImportDatabase, $ImportBatchesTable> {
  $$ImportBatchesTableFilterComposer({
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

  ColumnFilters<int> get createdAt => $composableBuilder(
    column: $table.createdAt,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get confirmedAt => $composableBuilder(
    column: $table.confirmedAt,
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

  ColumnFilters<String> get householdId => $composableBuilder(
    column: $table.householdId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get albumId => $composableBuilder(
    column: $table.albumId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get albumRole => $composableBuilder(
    column: $table.albumRole,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get albumAck => $composableBuilder(
    column: $table.albumAck,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get landingFolder => $composableBuilder(
    column: $table.landingFolder,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<bool> get cellularOk => $composableBuilder(
    column: $table.cellularOk,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get state => $composableBuilder(
    column: $table.state,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get reason => $composableBuilder(
    column: $table.reason,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get attentionSince => $composableBuilder(
    column: $table.attentionSince,
    builder: (column) => ColumnFilters(column),
  );
}

class $$ImportBatchesTableOrderingComposer
    extends Composer<_$ImportDatabase, $ImportBatchesTable> {
  $$ImportBatchesTableOrderingComposer({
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

  ColumnOrderings<int> get createdAt => $composableBuilder(
    column: $table.createdAt,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get confirmedAt => $composableBuilder(
    column: $table.confirmedAt,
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

  ColumnOrderings<String> get householdId => $composableBuilder(
    column: $table.householdId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get albumId => $composableBuilder(
    column: $table.albumId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get albumRole => $composableBuilder(
    column: $table.albumRole,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get albumAck => $composableBuilder(
    column: $table.albumAck,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get landingFolder => $composableBuilder(
    column: $table.landingFolder,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<bool> get cellularOk => $composableBuilder(
    column: $table.cellularOk,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get state => $composableBuilder(
    column: $table.state,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get reason => $composableBuilder(
    column: $table.reason,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get attentionSince => $composableBuilder(
    column: $table.attentionSince,
    builder: (column) => ColumnOrderings(column),
  );
}

class $$ImportBatchesTableAnnotationComposer
    extends Composer<_$ImportDatabase, $ImportBatchesTable> {
  $$ImportBatchesTableAnnotationComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  GeneratedColumn<String> get id =>
      $composableBuilder(column: $table.id, builder: (column) => column);

  GeneratedColumn<int> get createdAt =>
      $composableBuilder(column: $table.createdAt, builder: (column) => column);

  GeneratedColumn<int> get confirmedAt => $composableBuilder(
    column: $table.confirmedAt,
    builder: (column) => column,
  );

  GeneratedColumn<String> get server =>
      $composableBuilder(column: $table.server, builder: (column) => column);

  GeneratedColumn<String> get account =>
      $composableBuilder(column: $table.account, builder: (column) => column);

  GeneratedColumn<String> get householdId => $composableBuilder(
    column: $table.householdId,
    builder: (column) => column,
  );

  GeneratedColumn<String> get albumId =>
      $composableBuilder(column: $table.albumId, builder: (column) => column);

  GeneratedColumn<String> get albumRole =>
      $composableBuilder(column: $table.albumRole, builder: (column) => column);

  GeneratedColumn<String> get albumAck =>
      $composableBuilder(column: $table.albumAck, builder: (column) => column);

  GeneratedColumn<String> get landingFolder => $composableBuilder(
    column: $table.landingFolder,
    builder: (column) => column,
  );

  GeneratedColumn<bool> get cellularOk => $composableBuilder(
    column: $table.cellularOk,
    builder: (column) => column,
  );

  GeneratedColumn<String> get state =>
      $composableBuilder(column: $table.state, builder: (column) => column);

  GeneratedColumn<String> get reason =>
      $composableBuilder(column: $table.reason, builder: (column) => column);

  GeneratedColumn<int> get attentionSince => $composableBuilder(
    column: $table.attentionSince,
    builder: (column) => column,
  );
}

class $$ImportBatchesTableTableManager
    extends
        RootTableManager<
          _$ImportDatabase,
          $ImportBatchesTable,
          ImportBatchRow,
          $$ImportBatchesTableFilterComposer,
          $$ImportBatchesTableOrderingComposer,
          $$ImportBatchesTableAnnotationComposer,
          $$ImportBatchesTableCreateCompanionBuilder,
          $$ImportBatchesTableUpdateCompanionBuilder,
          (
            ImportBatchRow,
            BaseReferences<
              _$ImportDatabase,
              $ImportBatchesTable,
              ImportBatchRow
            >,
          ),
          ImportBatchRow,
          PrefetchHooks Function()
        > {
  $$ImportBatchesTableTableManager(
    _$ImportDatabase db,
    $ImportBatchesTable table,
  ) : super(
        TableManagerState(
          db: db,
          table: table,
          createFilteringComposer: () =>
              $$ImportBatchesTableFilterComposer($db: db, $table: table),
          createOrderingComposer: () =>
              $$ImportBatchesTableOrderingComposer($db: db, $table: table),
          createComputedFieldComposer: () =>
              $$ImportBatchesTableAnnotationComposer($db: db, $table: table),
          updateCompanionCallback:
              ({
                Value<String> id = const Value.absent(),
                Value<int> createdAt = const Value.absent(),
                Value<int?> confirmedAt = const Value.absent(),
                Value<String> server = const Value.absent(),
                Value<String> account = const Value.absent(),
                Value<String> householdId = const Value.absent(),
                Value<String?> albumId = const Value.absent(),
                Value<String?> albumRole = const Value.absent(),
                Value<String?> albumAck = const Value.absent(),
                Value<String?> landingFolder = const Value.absent(),
                Value<bool> cellularOk = const Value.absent(),
                Value<String> state = const Value.absent(),
                Value<String?> reason = const Value.absent(),
                Value<int?> attentionSince = const Value.absent(),
                Value<int> rowid = const Value.absent(),
              }) => ImportBatchesCompanion(
                id: id,
                createdAt: createdAt,
                confirmedAt: confirmedAt,
                server: server,
                account: account,
                householdId: householdId,
                albumId: albumId,
                albumRole: albumRole,
                albumAck: albumAck,
                landingFolder: landingFolder,
                cellularOk: cellularOk,
                state: state,
                reason: reason,
                attentionSince: attentionSince,
                rowid: rowid,
              ),
          createCompanionCallback:
              ({
                required String id,
                required int createdAt,
                Value<int?> confirmedAt = const Value.absent(),
                required String server,
                required String account,
                required String householdId,
                Value<String?> albumId = const Value.absent(),
                Value<String?> albumRole = const Value.absent(),
                Value<String?> albumAck = const Value.absent(),
                Value<String?> landingFolder = const Value.absent(),
                Value<bool> cellularOk = const Value.absent(),
                Value<String> state = const Value.absent(),
                Value<String?> reason = const Value.absent(),
                Value<int?> attentionSince = const Value.absent(),
                Value<int> rowid = const Value.absent(),
              }) => ImportBatchesCompanion.insert(
                id: id,
                createdAt: createdAt,
                confirmedAt: confirmedAt,
                server: server,
                account: account,
                householdId: householdId,
                albumId: albumId,
                albumRole: albumRole,
                albumAck: albumAck,
                landingFolder: landingFolder,
                cellularOk: cellularOk,
                state: state,
                reason: reason,
                attentionSince: attentionSince,
                rowid: rowid,
              ),
          withReferenceMapper: (p0) => p0
              .map(
                (e) => (
                  e.readTable<$ImportBatchesTable, ImportBatchRow>(table),
                  BaseReferences<
                    _$ImportDatabase,
                    $ImportBatchesTable,
                    ImportBatchRow
                  >(db, table, e),
                ),
              )
              .toList(),
          prefetchHooksCallback: null,
        ),
      );
}

typedef $$ImportBatchesTableProcessedTableManager =
    ProcessedTableManager<
      _$ImportDatabase,
      $ImportBatchesTable,
      ImportBatchRow,
      $$ImportBatchesTableFilterComposer,
      $$ImportBatchesTableOrderingComposer,
      $$ImportBatchesTableAnnotationComposer,
      $$ImportBatchesTableCreateCompanionBuilder,
      $$ImportBatchesTableUpdateCompanionBuilder,
      (
        ImportBatchRow,
        BaseReferences<_$ImportDatabase, $ImportBatchesTable, ImportBatchRow>,
      ),
      ImportBatchRow,
      PrefetchHooks Function()
    >;
typedef $$ImportItemsTableCreateCompanionBuilder =
    ImportItemsCompanion Function({
      required String id,
      required String batchId,
      Value<String?> groupId,
      required String part,
      required String stagedName,
      required String displayName,
      required String mediaType,
      required int size,
      Value<String?> blake3,
      Value<String> state,
      Value<String?> reason,
      Value<String?> uploadKey,
      Value<String?> uploadPath,
      required String createKey,
      Value<String?> createKeyRename,
      required String addKey,
      Value<String?> fileId,
      Value<String?> assetId,
      Value<bool> albumAdded,
      Value<int> attempts,
      Value<int?> nextAttemptAt,
      Value<String?> keyReplaced,
      Value<String?> createParent,
      Value<int> blobMisses,
      Value<int?> assetWaitSince,
      Value<int?> retriedAt,
      Value<int> rowid,
    });
typedef $$ImportItemsTableUpdateCompanionBuilder =
    ImportItemsCompanion Function({
      Value<String> id,
      Value<String> batchId,
      Value<String?> groupId,
      Value<String> part,
      Value<String> stagedName,
      Value<String> displayName,
      Value<String> mediaType,
      Value<int> size,
      Value<String?> blake3,
      Value<String> state,
      Value<String?> reason,
      Value<String?> uploadKey,
      Value<String?> uploadPath,
      Value<String> createKey,
      Value<String?> createKeyRename,
      Value<String> addKey,
      Value<String?> fileId,
      Value<String?> assetId,
      Value<bool> albumAdded,
      Value<int> attempts,
      Value<int?> nextAttemptAt,
      Value<String?> keyReplaced,
      Value<String?> createParent,
      Value<int> blobMisses,
      Value<int?> assetWaitSince,
      Value<int?> retriedAt,
      Value<int> rowid,
    });

class $$ImportItemsTableFilterComposer
    extends Composer<_$ImportDatabase, $ImportItemsTable> {
  $$ImportItemsTableFilterComposer({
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

  ColumnFilters<String> get batchId => $composableBuilder(
    column: $table.batchId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get groupId => $composableBuilder(
    column: $table.groupId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get part => $composableBuilder(
    column: $table.part,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get stagedName => $composableBuilder(
    column: $table.stagedName,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get displayName => $composableBuilder(
    column: $table.displayName,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get mediaType => $composableBuilder(
    column: $table.mediaType,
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

  ColumnFilters<String> get state => $composableBuilder(
    column: $table.state,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get reason => $composableBuilder(
    column: $table.reason,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get uploadKey => $composableBuilder(
    column: $table.uploadKey,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get uploadPath => $composableBuilder(
    column: $table.uploadPath,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get createKey => $composableBuilder(
    column: $table.createKey,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get createKeyRename => $composableBuilder(
    column: $table.createKeyRename,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get addKey => $composableBuilder(
    column: $table.addKey,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get fileId => $composableBuilder(
    column: $table.fileId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get assetId => $composableBuilder(
    column: $table.assetId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<bool> get albumAdded => $composableBuilder(
    column: $table.albumAdded,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get attempts => $composableBuilder(
    column: $table.attempts,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get nextAttemptAt => $composableBuilder(
    column: $table.nextAttemptAt,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get keyReplaced => $composableBuilder(
    column: $table.keyReplaced,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get createParent => $composableBuilder(
    column: $table.createParent,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get blobMisses => $composableBuilder(
    column: $table.blobMisses,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get assetWaitSince => $composableBuilder(
    column: $table.assetWaitSince,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get retriedAt => $composableBuilder(
    column: $table.retriedAt,
    builder: (column) => ColumnFilters(column),
  );
}

class $$ImportItemsTableOrderingComposer
    extends Composer<_$ImportDatabase, $ImportItemsTable> {
  $$ImportItemsTableOrderingComposer({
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

  ColumnOrderings<String> get batchId => $composableBuilder(
    column: $table.batchId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get groupId => $composableBuilder(
    column: $table.groupId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get part => $composableBuilder(
    column: $table.part,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get stagedName => $composableBuilder(
    column: $table.stagedName,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get displayName => $composableBuilder(
    column: $table.displayName,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get mediaType => $composableBuilder(
    column: $table.mediaType,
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

  ColumnOrderings<String> get state => $composableBuilder(
    column: $table.state,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get reason => $composableBuilder(
    column: $table.reason,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get uploadKey => $composableBuilder(
    column: $table.uploadKey,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get uploadPath => $composableBuilder(
    column: $table.uploadPath,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get createKey => $composableBuilder(
    column: $table.createKey,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get createKeyRename => $composableBuilder(
    column: $table.createKeyRename,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get addKey => $composableBuilder(
    column: $table.addKey,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get fileId => $composableBuilder(
    column: $table.fileId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get assetId => $composableBuilder(
    column: $table.assetId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<bool> get albumAdded => $composableBuilder(
    column: $table.albumAdded,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get attempts => $composableBuilder(
    column: $table.attempts,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get nextAttemptAt => $composableBuilder(
    column: $table.nextAttemptAt,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get keyReplaced => $composableBuilder(
    column: $table.keyReplaced,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get createParent => $composableBuilder(
    column: $table.createParent,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get blobMisses => $composableBuilder(
    column: $table.blobMisses,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get assetWaitSince => $composableBuilder(
    column: $table.assetWaitSince,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get retriedAt => $composableBuilder(
    column: $table.retriedAt,
    builder: (column) => ColumnOrderings(column),
  );
}

class $$ImportItemsTableAnnotationComposer
    extends Composer<_$ImportDatabase, $ImportItemsTable> {
  $$ImportItemsTableAnnotationComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  GeneratedColumn<String> get id =>
      $composableBuilder(column: $table.id, builder: (column) => column);

  GeneratedColumn<String> get batchId =>
      $composableBuilder(column: $table.batchId, builder: (column) => column);

  GeneratedColumn<String> get groupId =>
      $composableBuilder(column: $table.groupId, builder: (column) => column);

  GeneratedColumn<String> get part =>
      $composableBuilder(column: $table.part, builder: (column) => column);

  GeneratedColumn<String> get stagedName => $composableBuilder(
    column: $table.stagedName,
    builder: (column) => column,
  );

  GeneratedColumn<String> get displayName => $composableBuilder(
    column: $table.displayName,
    builder: (column) => column,
  );

  GeneratedColumn<String> get mediaType =>
      $composableBuilder(column: $table.mediaType, builder: (column) => column);

  GeneratedColumn<int> get size =>
      $composableBuilder(column: $table.size, builder: (column) => column);

  GeneratedColumn<String> get blake3 =>
      $composableBuilder(column: $table.blake3, builder: (column) => column);

  GeneratedColumn<String> get state =>
      $composableBuilder(column: $table.state, builder: (column) => column);

  GeneratedColumn<String> get reason =>
      $composableBuilder(column: $table.reason, builder: (column) => column);

  GeneratedColumn<String> get uploadKey =>
      $composableBuilder(column: $table.uploadKey, builder: (column) => column);

  GeneratedColumn<String> get uploadPath => $composableBuilder(
    column: $table.uploadPath,
    builder: (column) => column,
  );

  GeneratedColumn<String> get createKey =>
      $composableBuilder(column: $table.createKey, builder: (column) => column);

  GeneratedColumn<String> get createKeyRename => $composableBuilder(
    column: $table.createKeyRename,
    builder: (column) => column,
  );

  GeneratedColumn<String> get addKey =>
      $composableBuilder(column: $table.addKey, builder: (column) => column);

  GeneratedColumn<String> get fileId =>
      $composableBuilder(column: $table.fileId, builder: (column) => column);

  GeneratedColumn<String> get assetId =>
      $composableBuilder(column: $table.assetId, builder: (column) => column);

  GeneratedColumn<bool> get albumAdded => $composableBuilder(
    column: $table.albumAdded,
    builder: (column) => column,
  );

  GeneratedColumn<int> get attempts =>
      $composableBuilder(column: $table.attempts, builder: (column) => column);

  GeneratedColumn<int> get nextAttemptAt => $composableBuilder(
    column: $table.nextAttemptAt,
    builder: (column) => column,
  );

  GeneratedColumn<String> get keyReplaced => $composableBuilder(
    column: $table.keyReplaced,
    builder: (column) => column,
  );

  GeneratedColumn<String> get createParent => $composableBuilder(
    column: $table.createParent,
    builder: (column) => column,
  );

  GeneratedColumn<int> get blobMisses => $composableBuilder(
    column: $table.blobMisses,
    builder: (column) => column,
  );

  GeneratedColumn<int> get assetWaitSince => $composableBuilder(
    column: $table.assetWaitSince,
    builder: (column) => column,
  );

  GeneratedColumn<int> get retriedAt =>
      $composableBuilder(column: $table.retriedAt, builder: (column) => column);
}

class $$ImportItemsTableTableManager
    extends
        RootTableManager<
          _$ImportDatabase,
          $ImportItemsTable,
          ImportItemRow,
          $$ImportItemsTableFilterComposer,
          $$ImportItemsTableOrderingComposer,
          $$ImportItemsTableAnnotationComposer,
          $$ImportItemsTableCreateCompanionBuilder,
          $$ImportItemsTableUpdateCompanionBuilder,
          (
            ImportItemRow,
            BaseReferences<_$ImportDatabase, $ImportItemsTable, ImportItemRow>,
          ),
          ImportItemRow,
          PrefetchHooks Function()
        > {
  $$ImportItemsTableTableManager(_$ImportDatabase db, $ImportItemsTable table)
    : super(
        TableManagerState(
          db: db,
          table: table,
          createFilteringComposer: () =>
              $$ImportItemsTableFilterComposer($db: db, $table: table),
          createOrderingComposer: () =>
              $$ImportItemsTableOrderingComposer($db: db, $table: table),
          createComputedFieldComposer: () =>
              $$ImportItemsTableAnnotationComposer($db: db, $table: table),
          updateCompanionCallback:
              ({
                Value<String> id = const Value.absent(),
                Value<String> batchId = const Value.absent(),
                Value<String?> groupId = const Value.absent(),
                Value<String> part = const Value.absent(),
                Value<String> stagedName = const Value.absent(),
                Value<String> displayName = const Value.absent(),
                Value<String> mediaType = const Value.absent(),
                Value<int> size = const Value.absent(),
                Value<String?> blake3 = const Value.absent(),
                Value<String> state = const Value.absent(),
                Value<String?> reason = const Value.absent(),
                Value<String?> uploadKey = const Value.absent(),
                Value<String?> uploadPath = const Value.absent(),
                Value<String> createKey = const Value.absent(),
                Value<String?> createKeyRename = const Value.absent(),
                Value<String> addKey = const Value.absent(),
                Value<String?> fileId = const Value.absent(),
                Value<String?> assetId = const Value.absent(),
                Value<bool> albumAdded = const Value.absent(),
                Value<int> attempts = const Value.absent(),
                Value<int?> nextAttemptAt = const Value.absent(),
                Value<String?> keyReplaced = const Value.absent(),
                Value<String?> createParent = const Value.absent(),
                Value<int> blobMisses = const Value.absent(),
                Value<int?> assetWaitSince = const Value.absent(),
                Value<int?> retriedAt = const Value.absent(),
                Value<int> rowid = const Value.absent(),
              }) => ImportItemsCompanion(
                id: id,
                batchId: batchId,
                groupId: groupId,
                part: part,
                stagedName: stagedName,
                displayName: displayName,
                mediaType: mediaType,
                size: size,
                blake3: blake3,
                state: state,
                reason: reason,
                uploadKey: uploadKey,
                uploadPath: uploadPath,
                createKey: createKey,
                createKeyRename: createKeyRename,
                addKey: addKey,
                fileId: fileId,
                assetId: assetId,
                albumAdded: albumAdded,
                attempts: attempts,
                nextAttemptAt: nextAttemptAt,
                keyReplaced: keyReplaced,
                createParent: createParent,
                blobMisses: blobMisses,
                assetWaitSince: assetWaitSince,
                retriedAt: retriedAt,
                rowid: rowid,
              ),
          createCompanionCallback:
              ({
                required String id,
                required String batchId,
                Value<String?> groupId = const Value.absent(),
                required String part,
                required String stagedName,
                required String displayName,
                required String mediaType,
                required int size,
                Value<String?> blake3 = const Value.absent(),
                Value<String> state = const Value.absent(),
                Value<String?> reason = const Value.absent(),
                Value<String?> uploadKey = const Value.absent(),
                Value<String?> uploadPath = const Value.absent(),
                required String createKey,
                Value<String?> createKeyRename = const Value.absent(),
                required String addKey,
                Value<String?> fileId = const Value.absent(),
                Value<String?> assetId = const Value.absent(),
                Value<bool> albumAdded = const Value.absent(),
                Value<int> attempts = const Value.absent(),
                Value<int?> nextAttemptAt = const Value.absent(),
                Value<String?> keyReplaced = const Value.absent(),
                Value<String?> createParent = const Value.absent(),
                Value<int> blobMisses = const Value.absent(),
                Value<int?> assetWaitSince = const Value.absent(),
                Value<int?> retriedAt = const Value.absent(),
                Value<int> rowid = const Value.absent(),
              }) => ImportItemsCompanion.insert(
                id: id,
                batchId: batchId,
                groupId: groupId,
                part: part,
                stagedName: stagedName,
                displayName: displayName,
                mediaType: mediaType,
                size: size,
                blake3: blake3,
                state: state,
                reason: reason,
                uploadKey: uploadKey,
                uploadPath: uploadPath,
                createKey: createKey,
                createKeyRename: createKeyRename,
                addKey: addKey,
                fileId: fileId,
                assetId: assetId,
                albumAdded: albumAdded,
                attempts: attempts,
                nextAttemptAt: nextAttemptAt,
                keyReplaced: keyReplaced,
                createParent: createParent,
                blobMisses: blobMisses,
                assetWaitSince: assetWaitSince,
                retriedAt: retriedAt,
                rowid: rowid,
              ),
          withReferenceMapper: (p0) => p0
              .map(
                (e) => (
                  e.readTable<$ImportItemsTable, ImportItemRow>(table),
                  BaseReferences<
                    _$ImportDatabase,
                    $ImportItemsTable,
                    ImportItemRow
                  >(db, table, e),
                ),
              )
              .toList(),
          prefetchHooksCallback: null,
        ),
      );
}

typedef $$ImportItemsTableProcessedTableManager =
    ProcessedTableManager<
      _$ImportDatabase,
      $ImportItemsTable,
      ImportItemRow,
      $$ImportItemsTableFilterComposer,
      $$ImportItemsTableOrderingComposer,
      $$ImportItemsTableAnnotationComposer,
      $$ImportItemsTableCreateCompanionBuilder,
      $$ImportItemsTableUpdateCompanionBuilder,
      (
        ImportItemRow,
        BaseReferences<_$ImportDatabase, $ImportItemsTable, ImportItemRow>,
      ),
      ImportItemRow,
      PrefetchHooks Function()
    >;
typedef $$LandingFoldersTableCreateCompanionBuilder =
    LandingFoldersCompanion Function({
      Value<int> id,
      required String server,
      required String account,
      required String householdId,
      required String folderId,
      required String name,
      required int createdAt,
      Value<int?> verifiedAt,
      Value<String?> audienceSeen,
      Value<String?> audienceAck,
      Value<int?> audienceAckAt,
    });
typedef $$LandingFoldersTableUpdateCompanionBuilder =
    LandingFoldersCompanion Function({
      Value<int> id,
      Value<String> server,
      Value<String> account,
      Value<String> householdId,
      Value<String> folderId,
      Value<String> name,
      Value<int> createdAt,
      Value<int?> verifiedAt,
      Value<String?> audienceSeen,
      Value<String?> audienceAck,
      Value<int?> audienceAckAt,
    });

class $$LandingFoldersTableFilterComposer
    extends Composer<_$ImportDatabase, $LandingFoldersTable> {
  $$LandingFoldersTableFilterComposer({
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

  ColumnFilters<String> get server => $composableBuilder(
    column: $table.server,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get account => $composableBuilder(
    column: $table.account,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get householdId => $composableBuilder(
    column: $table.householdId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get folderId => $composableBuilder(
    column: $table.folderId,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get name => $composableBuilder(
    column: $table.name,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get createdAt => $composableBuilder(
    column: $table.createdAt,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get verifiedAt => $composableBuilder(
    column: $table.verifiedAt,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get audienceSeen => $composableBuilder(
    column: $table.audienceSeen,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<String> get audienceAck => $composableBuilder(
    column: $table.audienceAck,
    builder: (column) => ColumnFilters(column),
  );

  ColumnFilters<int> get audienceAckAt => $composableBuilder(
    column: $table.audienceAckAt,
    builder: (column) => ColumnFilters(column),
  );
}

class $$LandingFoldersTableOrderingComposer
    extends Composer<_$ImportDatabase, $LandingFoldersTable> {
  $$LandingFoldersTableOrderingComposer({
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

  ColumnOrderings<String> get server => $composableBuilder(
    column: $table.server,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get account => $composableBuilder(
    column: $table.account,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get householdId => $composableBuilder(
    column: $table.householdId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get folderId => $composableBuilder(
    column: $table.folderId,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get name => $composableBuilder(
    column: $table.name,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get createdAt => $composableBuilder(
    column: $table.createdAt,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get verifiedAt => $composableBuilder(
    column: $table.verifiedAt,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get audienceSeen => $composableBuilder(
    column: $table.audienceSeen,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<String> get audienceAck => $composableBuilder(
    column: $table.audienceAck,
    builder: (column) => ColumnOrderings(column),
  );

  ColumnOrderings<int> get audienceAckAt => $composableBuilder(
    column: $table.audienceAckAt,
    builder: (column) => ColumnOrderings(column),
  );
}

class $$LandingFoldersTableAnnotationComposer
    extends Composer<_$ImportDatabase, $LandingFoldersTable> {
  $$LandingFoldersTableAnnotationComposer({
    required super.$db,
    required super.$table,
    super.joinBuilder,
    super.$addJoinBuilderToRootComposer,
    super.$removeJoinBuilderFromRootComposer,
  });
  GeneratedColumn<int> get id =>
      $composableBuilder(column: $table.id, builder: (column) => column);

  GeneratedColumn<String> get server =>
      $composableBuilder(column: $table.server, builder: (column) => column);

  GeneratedColumn<String> get account =>
      $composableBuilder(column: $table.account, builder: (column) => column);

  GeneratedColumn<String> get householdId => $composableBuilder(
    column: $table.householdId,
    builder: (column) => column,
  );

  GeneratedColumn<String> get folderId =>
      $composableBuilder(column: $table.folderId, builder: (column) => column);

  GeneratedColumn<String> get name =>
      $composableBuilder(column: $table.name, builder: (column) => column);

  GeneratedColumn<int> get createdAt =>
      $composableBuilder(column: $table.createdAt, builder: (column) => column);

  GeneratedColumn<int> get verifiedAt => $composableBuilder(
    column: $table.verifiedAt,
    builder: (column) => column,
  );

  GeneratedColumn<String> get audienceSeen => $composableBuilder(
    column: $table.audienceSeen,
    builder: (column) => column,
  );

  GeneratedColumn<String> get audienceAck => $composableBuilder(
    column: $table.audienceAck,
    builder: (column) => column,
  );

  GeneratedColumn<int> get audienceAckAt => $composableBuilder(
    column: $table.audienceAckAt,
    builder: (column) => column,
  );
}

class $$LandingFoldersTableTableManager
    extends
        RootTableManager<
          _$ImportDatabase,
          $LandingFoldersTable,
          LandingFolderRow,
          $$LandingFoldersTableFilterComposer,
          $$LandingFoldersTableOrderingComposer,
          $$LandingFoldersTableAnnotationComposer,
          $$LandingFoldersTableCreateCompanionBuilder,
          $$LandingFoldersTableUpdateCompanionBuilder,
          (
            LandingFolderRow,
            BaseReferences<
              _$ImportDatabase,
              $LandingFoldersTable,
              LandingFolderRow
            >,
          ),
          LandingFolderRow,
          PrefetchHooks Function()
        > {
  $$LandingFoldersTableTableManager(
    _$ImportDatabase db,
    $LandingFoldersTable table,
  ) : super(
        TableManagerState(
          db: db,
          table: table,
          createFilteringComposer: () =>
              $$LandingFoldersTableFilterComposer($db: db, $table: table),
          createOrderingComposer: () =>
              $$LandingFoldersTableOrderingComposer($db: db, $table: table),
          createComputedFieldComposer: () =>
              $$LandingFoldersTableAnnotationComposer($db: db, $table: table),
          updateCompanionCallback:
              ({
                Value<int> id = const Value.absent(),
                Value<String> server = const Value.absent(),
                Value<String> account = const Value.absent(),
                Value<String> householdId = const Value.absent(),
                Value<String> folderId = const Value.absent(),
                Value<String> name = const Value.absent(),
                Value<int> createdAt = const Value.absent(),
                Value<int?> verifiedAt = const Value.absent(),
                Value<String?> audienceSeen = const Value.absent(),
                Value<String?> audienceAck = const Value.absent(),
                Value<int?> audienceAckAt = const Value.absent(),
              }) => LandingFoldersCompanion(
                id: id,
                server: server,
                account: account,
                householdId: householdId,
                folderId: folderId,
                name: name,
                createdAt: createdAt,
                verifiedAt: verifiedAt,
                audienceSeen: audienceSeen,
                audienceAck: audienceAck,
                audienceAckAt: audienceAckAt,
              ),
          createCompanionCallback:
              ({
                Value<int> id = const Value.absent(),
                required String server,
                required String account,
                required String householdId,
                required String folderId,
                required String name,
                required int createdAt,
                Value<int?> verifiedAt = const Value.absent(),
                Value<String?> audienceSeen = const Value.absent(),
                Value<String?> audienceAck = const Value.absent(),
                Value<int?> audienceAckAt = const Value.absent(),
              }) => LandingFoldersCompanion.insert(
                id: id,
                server: server,
                account: account,
                householdId: householdId,
                folderId: folderId,
                name: name,
                createdAt: createdAt,
                verifiedAt: verifiedAt,
                audienceSeen: audienceSeen,
                audienceAck: audienceAck,
                audienceAckAt: audienceAckAt,
              ),
          withReferenceMapper: (p0) => p0
              .map(
                (e) => (
                  e.readTable<$LandingFoldersTable, LandingFolderRow>(table),
                  BaseReferences<
                    _$ImportDatabase,
                    $LandingFoldersTable,
                    LandingFolderRow
                  >(db, table, e),
                ),
              )
              .toList(),
          prefetchHooksCallback: null,
        ),
      );
}

typedef $$LandingFoldersTableProcessedTableManager =
    ProcessedTableManager<
      _$ImportDatabase,
      $LandingFoldersTable,
      LandingFolderRow,
      $$LandingFoldersTableFilterComposer,
      $$LandingFoldersTableOrderingComposer,
      $$LandingFoldersTableAnnotationComposer,
      $$LandingFoldersTableCreateCompanionBuilder,
      $$LandingFoldersTableUpdateCompanionBuilder,
      (
        LandingFolderRow,
        BaseReferences<
          _$ImportDatabase,
          $LandingFoldersTable,
          LandingFolderRow
        >,
      ),
      LandingFolderRow,
      PrefetchHooks Function()
    >;

class $ImportDatabaseManager {
  final _$ImportDatabase _db;
  $ImportDatabaseManager(this._db);
  $$ImportScopesTableTableManager get importScopes =>
      $$ImportScopesTableTableManager(_db, _db.importScopes);
  $$ImportBatchesTableTableManager get importBatches =>
      $$ImportBatchesTableTableManager(_db, _db.importBatches);
  $$ImportItemsTableTableManager get importItems =>
      $$ImportItemsTableTableManager(_db, _db.importItems);
  $$LandingFoldersTableTableManager get landingFolders =>
      $$LandingFoldersTableTableManager(_db, _db.landingFolders);
}
