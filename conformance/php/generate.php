<?php

// Runs every case in ../cases through wildside/userstamps 4.0.0 on Illuminate Eloquent + SQLite
// and writes ../fixtures/<group>.json with a provenance header.

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

use Illuminate\Config\Repository as ConfigRepository;
use Illuminate\Container\Container;
use Illuminate\Database\Capsule\Manager as Capsule;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\SoftDeletes;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Events\Dispatcher;
use Illuminate\Support\Facades\Facade;
use Mattiverse\Userstamps\Traits\Userstamps as UserstampsTrait;
use Mattiverse\Userstamps\Userstamps;
use Mattiverse\Userstamps\UserstampsServiceProvider;

// Minimal global config() helper matching Laravel's helper for Traits\Userstamps::getUserClass().
if (! function_exists('config')) {
    function config(?string $key = null, mixed $default = null): mixed
    {
        $config = Container::getInstance()->make('config');
        if ($key === null) {
            return $config;
        }
        return $config->get($key, $default);
    }
}

final class FakeAuthManager
{
    public mixed $currentId = null;

    public function id(): mixed
    {
        return $this->currentId;
    }

    public function loginUsingId(mixed $id): void
    {
        $this->currentId = $id;
    }

    public function logout(): void
    {
        $this->currentId = null;
    }
}

final class SyntheticUser extends Model
{
    public $timestamps = false;
    protected $table = 'users';
    protected $guarded = [];
}

class StandardFoo extends Model
{
    use UserstampsTrait;

    public $timestamps = false;
    protected $table = 'foos';
    protected $guarded = [];
}

class SoftDeletesFoo extends Model
{
    use SoftDeletes, UserstampsTrait;

    protected $table = 'foos';
    protected $guarded = [];
}

class CustomColumnsFoo extends Model
{
    use SoftDeletes, UserstampsTrait;

    protected $table = 'foos';
    protected $guarded = [];

    const CREATED_BY = 'alt_created_by';
    const UPDATED_BY = 'alt_updated_by';
    const DELETED_BY = 'alt_deleted_by';
}

class NullColumnsFoo extends Model
{
    use SoftDeletes, UserstampsTrait;

    protected $table = 'foos';
    protected $guarded = [];

    const CREATED_BY = null;
    const UPDATED_BY = null;
    const DELETED_BY = null;
}

class NullCreatedOnlyFoo extends Model
{
    use SoftDeletes, UserstampsTrait;

    protected $table = 'foos';
    protected $guarded = [];

    const CREATED_BY = null;
}

class NullUpdatedOnlyFoo extends Model
{
    use SoftDeletes, UserstampsTrait;

    protected $table = 'foos';
    protected $guarded = [];

    const UPDATED_BY = null;
}

class NullDeletedOnlyFoo extends Model
{
    use SoftDeletes, UserstampsTrait;

    protected $table = 'foos';
    protected $guarded = [];

    const DELETED_BY = null;
}

class UuidSoftDeletesFoo extends Model
{
    use SoftDeletes, UserstampsTrait;

    protected $table = 'uuid_foos';
    protected $guarded = [];
}

class DefaultColumnsFoo extends Model
{
    use UserstampsTrait;

    public $timestamps = false;
    protected $table = 'default_foos';
    protected $guarded = [];
}

function resetResolver(): void
{
    $reset = Closure::bind(static function (): void {
        Userstamps::$resolveUsingCallback = null;
    }, null, Userstamps::class);
    $reset();
}

/** @return class-string<Model> */
function modelClass(string $name): string
{
    return match ($name) {
        'standard' => StandardFoo::class,
        'soft_deletes' => SoftDeletesFoo::class,
        'custom_columns' => CustomColumnsFoo::class,
        'null_columns' => NullColumnsFoo::class,
        'null_created_only' => NullCreatedOnlyFoo::class,
        'null_updated_only' => NullUpdatedOnlyFoo::class,
        'null_deleted_only' => NullDeletedOnlyFoo::class,
        'uuid_soft_deletes' => UuidSoftDeletesFoo::class,
        'defaults' => DefaultColumnsFoo::class,
        default => throw new InvalidArgumentException("unknown model {$name}"),
    };
}

function setupTables(Capsule $capsule): void
{
    $schema = $capsule->schema();
    $conn = $capsule->getConnection();
    $conn->unprepared('DROP TRIGGER IF EXISTS foos_after_delete');
    $schema->dropIfExists('delete_audit');
    $schema->dropIfExists('default_foos');
    $schema->dropIfExists('uuid_foos');
    $schema->dropIfExists('foos');
    $schema->dropIfExists('users');
    $schema->dropIfExists('migration_target');

    $schema->create('users', function (Blueprint $table): void {
        $table->increments('id');
        $table->string('name');
    });

    $schema->create('foos', function (Blueprint $table): void {
        $table->increments('id');
        $table->string('bar');
        $table->timestamps();
        $table->softDeletes();
        $table->unsignedBigInteger('created_by')->nullable();
        $table->unsignedBigInteger('updated_by')->nullable();
        $table->unsignedBigInteger('deleted_by')->nullable();
        $table->unsignedBigInteger('alt_created_by')->nullable();
        $table->unsignedBigInteger('alt_updated_by')->nullable();
        $table->unsignedBigInteger('alt_deleted_by')->nullable();
    });

    $schema->create('default_foos', function (Blueprint $table): void {
        $table->increments('id');
        $table->string('bar');
        $table->softDeletes();
        $table->unsignedBigInteger('created_by')->nullable()->default(99);
        $table->unsignedBigInteger('updated_by')->nullable()->default(99);
        $table->unsignedBigInteger('deleted_by')->nullable()->default(99);
    });

    $schema->create('delete_audit', function (Blueprint $table): void {
        $table->increments('id');
        $table->unsignedBigInteger('row_id');
        $table->unsignedBigInteger('deleted_by')->nullable();
    });

    $conn->unprepared(
        'CREATE TRIGGER foos_after_delete AFTER DELETE ON foos '
        . 'BEGIN INSERT INTO delete_audit (row_id, deleted_by) VALUES (OLD.id, OLD.deleted_by); END'
    );

    $schema->create('uuid_foos', function (Blueprint $table): void {
        $table->increments('id');
        $table->string('bar');
        $table->timestamps();
        $table->softDeletes();
        $table->uuid('created_by')->nullable();
        $table->uuid('updated_by')->nullable();
        $table->uuid('deleted_by')->nullable();
    });

    foreach ([1 => 'User One', 2 => 'User Two', 3 => 'User Three'] as $id => $name) {
        SyntheticUser::create(['id' => $id, 'name' => $name]);
    }
}

/** @return array<string, mixed> */
function stampValues(Model $model, string $modelKind): array
{
    if ($modelKind === 'uuid_soft_deletes' || $modelKind === 'defaults') {
        return [
            'created_by' => $model->getAttribute('created_by'),
            'updated_by' => $model->getAttribute('updated_by'),
            'deleted_by' => $model->getAttribute('deleted_by'),
        ];
    }

    return [
        'created_by' => $model->getAttribute('created_by'),
        'updated_by' => $model->getAttribute('updated_by'),
        'deleted_by' => $model->getAttribute('deleted_by'),
        'alt_created_by' => $model->getAttribute('alt_created_by'),
        'alt_updated_by' => $model->getAttribute('alt_updated_by'),
        'alt_deleted_by' => $model->getAttribute('alt_deleted_by'),
    ];
}

/** @return array<string, mixed>|null */
function dbSnapshot(Capsule $capsule, string $table, int $id, string $modelKind): ?array
{
    $row = $capsule->getConnection()->table($table)->where('id', $id)->first();
    if ($row === null) {
        return null;
    }

    $base = [
        'bar' => $row->bar,
        'trashed' => $row->deleted_at !== null,
        'created_by' => $row->created_by,
        'updated_by' => $row->updated_by,
        'deleted_by' => $row->deleted_by,
    ];

    if ($modelKind !== 'uuid_soft_deletes' && $modelKind !== 'defaults') {
        $base['alt_created_by'] = $row->alt_created_by;
        $base['alt_updated_by'] = $row->alt_updated_by;
        $base['alt_deleted_by'] = $row->alt_deleted_by;
    }

    return $base;
}

/** @param array<string, mixed> $case */
function runLifecycleCase(Capsule $capsule, FakeAuthManager $auth, array $case): array
{
    setupTables($capsule);
    $auth->logout();
    resetResolver();

    $class = modelClass($case['model']);
    $probe = new $class();
    $table = $probe->getTable();
    $model = null;
    $stepOutputs = [];

    foreach ($case['steps'] as $step) {
        $op = $step['op'];
        switch ($op) {
            case 'auth':
                if ($step['user_id'] === null) {
                    $auth->logout();
                } else {
                    $auth->loginUsingId($step['user_id']);
                }
                break;

            case 'resolver':
                $mode = $step['mode'] ?? 'value';
                if ($mode === 'clear') {
                    resetResolver();
                } elseif ($mode === 'return_null') {
                    Userstamps::resolveUsing(static fn () => null);
                } else {
                    $val = $step['value'];
                    Userstamps::resolveUsing(static fn () => $val);
                }
                break;

            case 'create':
                $attrs = array_merge(['bar' => $step['bar']], $step['explicit'] ?? []);
                $model = $class::create($attrs);
                $db = dbSnapshot($capsule, $table, (int) $model->getKey(), $case['model']);
                $stepOutputs[] = [
                    'op' => $op,
                    'is_userstamping' => $model->isUserstamping(),
                    'exists_in_db' => $db !== null,
                    'trashed' => $db['trashed'] ?? false,
                    'memory' => stampValues($model, $case['model']),
                    'db' => $db,
                ];
                break;

            case 'create_stopped':
                $model = new $class(['bar' => $step['bar']]);
                $model->stopUserstamping();
                $model->save();
                $db = dbSnapshot($capsule, $table, (int) $model->getKey(), $case['model']);
                $stepOutputs[] = [
                    'op' => $op,
                    'is_userstamping' => $model->isUserstamping(),
                    'exists_in_db' => $db !== null,
                    'trashed' => $db['trashed'] ?? false,
                    'memory' => stampValues($model, $case['model']),
                    'db' => $db,
                ];
                break;

            case 'update':
                assert($model !== null);
                $model->update(['bar' => $step['bar']]);
                $db = dbSnapshot($capsule, $table, (int) $model->getKey(), $case['model']);
                $stepOutputs[] = [
                    'op' => $op,
                    'is_userstamping' => $model->isUserstamping(),
                    'exists_in_db' => $db !== null,
                    'trashed' => $db['trashed'] ?? false,
                    'memory' => stampValues($model, $case['model']),
                    'db' => $db,
                ];
                break;

            case 'stop_userstamping':
                assert($model !== null);
                $model->stopUserstamping();
                $stepOutputs[] = [
                    'op' => $op,
                    'is_userstamping' => $model->isUserstamping(),
                ];
                break;

            case 'start_userstamping':
                assert($model !== null);
                $model->startUserstamping();
                $stepOutputs[] = [
                    'op' => $op,
                    'is_userstamping' => $model->isUserstamping(),
                ];
                break;

            case 'delete':
                assert($model !== null);
                if (array_key_exists('explicit_deleted_by', $step)) {
                    $delCol = $model->getDeletedByColumn();
                    if ($delCol !== null) {
                        $model->setAttribute($delCol, $step['explicit_deleted_by']);
                    }
                }
                $model->delete();
                $db = dbSnapshot($capsule, $table, (int) $model->getKey(), $case['model']);
                $stepOutputs[] = [
                    'op' => $op,
                    'is_userstamping' => $model->isUserstamping(),
                    'exists_in_db' => $db !== null,
                    'trashed' => $db['trashed'] ?? false,
                    'memory' => stampValues($model, $case['model']),
                    'db' => $db,
                ];
                break;

            case 'reload':
                assert($model !== null);
                $model = $class::withTrashed()->find($model->getKey());
                assert($model !== null);
                break;

            case 'restore':
                assert($model !== null);
                $model->restore();
                $db = dbSnapshot($capsule, $table, (int) $model->getKey(), $case['model']);
                $stepOutputs[] = [
                    'op' => $op,
                    'is_userstamping' => $model->isUserstamping(),
                    'exists_in_db' => $db !== null,
                    'trashed' => $db['trashed'] ?? false,
                    'memory' => stampValues($model, $case['model']),
                    'db' => $db,
                ];
                break;

            case 'force_delete':
                assert($model !== null);
                $id = (int) $model->getKey();
                $model->forceDelete();
                $db = dbSnapshot($capsule, $table, $id, $case['model']);
                $auditRow = $capsule->getConnection()->table('delete_audit')->where('row_id', $id)->first();
                $stepOutputs[] = [
                    'op' => $op,
                    'is_userstamping' => $model->isUserstamping(),
                    'exists_in_db' => $db !== null,
                    'trashed' => method_exists($model, 'trashed') ? $model->trashed() : false,
                    'trigger_deleted_by' => $auditRow?->deleted_by,
                    'memory' => stampValues($model, $case['model']),
                    'db' => $db,
                ];
                break;

            default:
                throw new InvalidArgumentException("unknown step op {$op}");
        }
    }

    return [
        'using_soft_deletes' => $class::usingSoftDeletes(),
        'columns' => [
            'created_by' => $probe->getCreatedByColumn(),
            'updated_by' => $probe->getUpdatedByColumn(),
            'deleted_by' => $probe->getDeletedByColumn(),
        ],
        'steps' => $stepOutputs,
    ];
}

/** @param array<string, mixed> $case */
function runRelationsCase(Capsule $capsule, FakeAuthManager $auth, array $case): array
{
    setupTables($capsule);
    $auth->logout();
    resetResolver();

    $class = modelClass($case['model']);
    $model = null;

    foreach ($case['steps'] as $step) {
        switch ($step['op']) {
            case 'auth':
                if ($step['user_id'] === null) {
                    $auth->logout();
                } else {
                    $auth->loginUsingId($step['user_id']);
                }
                break;
            case 'create':
                $model = $class::create(['bar' => $step['bar']]);
                break;
            case 'update':
                assert($model !== null);
                $model->update(['bar' => $step['bar']]);
                break;
            case 'delete':
                assert($model !== null);
                $model->delete();
                break;
            case 'restore':
                assert($model !== null);
                $model->restore();
                break;
            default:
                throw new InvalidArgumentException("unknown relations step op {$step['op']}");
        }
    }

    assert($model !== null);
    $fresh = $class::withTrashed()->find($model->getKey());
    assert($fresh !== null);

    $creator = $fresh->creator;
    $editor = $fresh->editor;
    $destroyer = $fresh->destroyer;

    return [
        'creator' => $creator === null ? null : ['id' => $creator->id, 'name' => $creator->name],
        'editor' => $editor === null ? null : ['id' => $editor->id, 'name' => $editor->name],
        'destroyer' => $destroyer === null ? null : ['id' => $destroyer->id, 'name' => $destroyer->name],
    ];
}

/** @param array<string, mixed> $case */
function runQueryScopeCase(Capsule $capsule, FakeAuthManager $auth, array $case): array
{
    setupTables($capsule);
    $auth->logout();
    resetResolver();

    $class = modelClass($case['model']);
    $table = (new $class())->getTable();

    foreach ($case['seed'] as $row) {
        if ($row['auth'] === null) {
            $auth->logout();
        } else {
            $auth->loginUsingId($row['auth']);
        }
        $created = $class::create(['bar' => $row['bar']]);
        if (array_key_exists('soft_delete_as', $row)) {
            if ($row['soft_delete_as'] === null) {
                $auth->logout();
            } else {
                $auth->loginUsingId($row['soft_delete_as']);
            }
            $created->delete();
        }
    }

    $action = $case['action'];
    if ($action['auth'] === null) {
        $auth->logout();
    } else {
        $auth->loginUsingId($action['auth']);
    }
    if (array_key_exists('resolver', $action)) {
        $val = $action['resolver'];
        Userstamps::resolveUsing(static fn () => $val);
    }

    $scope = $action['scope'] ?? 'default';
    $query = match ($scope) {
        'default' => $class::where('bar', $action['where_bar']),
        'with_trashed' => $class::withTrashed()->where('bar', $action['where_bar']),
        'only_trashed' => $class::onlyTrashed()->where('bar', $action['where_bar']),
        default => throw new InvalidArgumentException("unknown query scope {$scope}"),
    };

    $affected = match ($action['op']) {
        'update_with_userstamps' => $query->updateWithUserstamps(['bar' => $action['set_bar']]),
        'delete_with_userstamps' => $query->deleteWithUserstamps(),
        default => throw new InvalidArgumentException("unknown query action {$action['op']}"),
    };

    $rows = [];
    foreach ($capsule->getConnection()->table($table)->orderBy('id')->get() as $r) {
        $rows[] = [
            'id' => (int) $r->id,
            'bar' => $r->bar,
            'trashed' => $r->deleted_at !== null,
            'created_by' => $r->created_by,
            'updated_by' => $r->updated_by,
            'deleted_by' => $r->deleted_by,
            'alt_created_by' => $r->alt_created_by,
            'alt_updated_by' => $r->alt_updated_by,
            'alt_deleted_by' => $r->alt_deleted_by,
        ];
    }

    $result = [
        'affected' => (int) $affected,
        'rows' => $rows,
    ];

    $auditRows = [];
    foreach ($capsule->getConnection()->table('delete_audit')->orderBy('id')->get() as $a) {
        $auditRows[] = [
            'row_id' => (int) $a->row_id,
            'deleted_by' => $a->deleted_by,
        ];
    }
    if (! empty($auditRows)) {
        $result['delete_audit'] = $auditRows;
    }

    return $result;
}

/** @param array<string, mixed> $case */
function runMigrationCase(Capsule $capsule, array $case): array
{
    $schema = $capsule->schema();
    $schema->dropIfExists('migration_target');

    $schema->create('migration_target', function (Blueprint $table) use ($case): void {
        foreach ($case['create'] as $op) {
            match ($op) {
                'id' => $table->id(),
                'uuid_id' => $table->uuid('id')->primary(),
                'userstamps' => $table->userstamps(),
                'userstampSoftDeletes' => $table->userstampSoftDeletes(),
                'userstampsUuid' => $table->userstampsUuid(),
                'userstampsUuidSoftDeletes' => $table->userstampsUuidSoftDeletes(),
                default => throw new InvalidArgumentException("unknown create op {$op}"),
            };
        }
    });

    if (! empty($case['alter'])) {
        $schema->table('migration_target', function (Blueprint $table) use ($case): void {
            foreach ($case['alter'] as $op) {
                match ($op) {
                    'dropUserstamps' => $table->dropUserstamps(),
                    'dropUserstampSoftDeletes' => $table->dropUserstampSoftDeletes(),
                    'dropUserstampsUuid' => $table->dropUserstampsUuid(),
                    'dropUserstampsUuidSoftDeletes' => $table->dropUserstampsUuidSoftDeletes(),
                    default => throw new InvalidArgumentException("unknown alter op {$op}"),
                };
            }
        });
    }

    $rawColumns = $capsule->getConnection()->select('PRAGMA table_info(migration_target)');
    $columns = [];
    foreach ($rawColumns as $col) {
        $columns[] = [
            'name' => $col->name,
            'type' => strtolower((string) $col->type),
            'nullable' => ((int) $col->notnull) === 0,
        ];
    }

    return [
        'columns' => $columns,
    ];
}

// Bootstrap container, facades, auth, config, database, and UserstampsServiceProvider.
$container = new Container();
Container::setInstance($container);
Facade::setFacadeApplication($container);

$auth = new FakeAuthManager();
$config = new ConfigRepository([
    'auth' => [
        'providers' => [
            'users' => [
                'model' => SyntheticUser::class,
            ],
        ],
    ],
]);

$container->instance('auth', $auth);
$container->instance('config', $config);

$capsule = new Capsule($container);
$capsule->addConnection([
    'driver' => 'sqlite',
    'database' => ':memory:',
    'prefix' => '',
]);
$capsule->setEventDispatcher(new Dispatcher($container));
$capsule->setAsGlobal();
$capsule->bootEloquent();

$provider = new UserstampsServiceProvider($container);
$provider->boot();

// Gather provenance.
$casesDir = dirname(__DIR__) . '/cases';
$outDir = dirname(__DIR__) . '/fixtures';
@mkdir($outDir, 0o755, true);

$installed = json_decode((string) file_get_contents(__DIR__ . '/vendor/composer/installed.json'), true, flags: JSON_THROW_ON_ERROR);
$versions = [];
foreach ($installed['packages'] ?? $installed as $package) {
    $versions[$package['name']] = $package['version'];
}
ksort($versions);

$caseFiles = glob($casesDir . '/*.json') ?: [];
sort($caseFiles);

foreach ($caseFiles as $file) {
    $group = basename($file, '.json');
    $spec = json_decode((string) file_get_contents($file), true, flags: JSON_THROW_ON_ERROR);
    $out = [];
    foreach ($spec['cases'] as $case) {
        $result = match ($group) {
            'lifecycle', 'columns-and-resolver' => runLifecycleCase($capsule, $auth, $case),
            'relations' => runRelationsCase($capsule, $auth, $case),
            'query-scope' => runQueryScopeCase($capsule, $auth, $case),
            'migrations' => runMigrationCase($capsule, $case),
            default => throw new InvalidArgumentException("unknown case group {$group}"),
        };
        $out[] = [
            'id' => $case['id'],
            'in' => array_diff_key($case, ['id' => true]),
            'out' => $result,
        ];
    }

    $fixture = [
        'generated_by' => [
            'generator' => 'conformance/php/generate.php',
            'php' => PHP_VERSION,
            'packages' => $versions,
        ],
        'group' => $group,
        'cases' => $out,
    ];

    file_put_contents(
        "$outDir/$group.json",
        json_encode($fixture, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE) . "\n"
    );
}
