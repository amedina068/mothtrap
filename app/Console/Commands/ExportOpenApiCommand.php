<?php

namespace App\Console\Commands;

use App\Console\Commands\Concerns\WritesJsonOutput;
use App\Support\ServerTokens;
use Dedoc\Scramble\Generator;
use Dedoc\Scramble\Scramble;
use Illuminate\Console\Command;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\File;
use Illuminate\Support\Facades\URL;
use Symfony\Component\Yaml\Yaml;

/**
 * Writes the OpenAPI document that Scramble makes from the API routes (the
 * BYOMailer pattern).
 *
 * The output must be the same on each computer, because a test compares
 * the file with a new export. So the command uses a placeholder host and a
 * fixed title, not APP_URL and APP_NAME.
 *
 * With `--json`, the command writes no file. The `data` of the JSON object is
 * the document. The output masks each token.
 */
class ExportOpenApiCommand extends Command
{
    use WritesJsonOutput;

    public const PLACEHOLDER_URL = 'https://rustybar.example.com';

    protected $signature = 'rustybar:openapi
        {--yaml=docs/api/openapi.yaml : The path of the YAML file}
        {--stdout : Write the YAML to stdout and write no file}
        {--json : Write the document as one JSON object to stdout and write no file}';

    protected $description = 'Write the OpenAPI document of the REST API as YAML';

    public function handle(Generator $generator): int
    {
        if ($this->wantsJson()) {
            return $this->respond(self::EXIT_OK, self::maskTokensIn(self::document($generator)));
        }

        if (! class_exists(Yaml::class)) {
            $this->components->error('symfony/yaml is not installed. Run composer install with the dev packages.');

            return self::FAILURE;
        }

        $yaml = ServerTokens::maskIn(self::toYaml(self::document($generator)));

        if ($this->option('stdout')) {
            $this->output->write($yaml);

            return self::SUCCESS;
        }

        $path = (string) $this->option('yaml');
        $path = str_starts_with($path, '/') ? $path : base_path($path);

        File::ensureDirectoryExists(dirname($path));
        File::put($path, $yaml);

        $this->components->info("Wrote {$path}.");

        return self::SUCCESS;
    }

    /**
     * @return array<string, mixed>
     */
    public static function document(Generator $generator): array
    {
        $name = config('app.name');
        $connection = config('database.default');
        config(['app.name' => 'rustybar']);

        // Scramble reads the columns of the models. A new SQLite database in
        // memory gives the same schema on each computer.
        if (! app()->runningUnitTests()) {
            config(['database.connections.openapi' => ['driver' => 'sqlite', 'database' => ':memory:', 'prefix' => '', 'foreign_key_constraints' => true]]);
            config(['database.default' => 'openapi']);
            Artisan::call('migrate', ['--database' => 'openapi', '--force' => true]);
        }

        URL::forceRootUrl(self::PLACEHOLDER_URL);
        URL::forceScheme('https');

        try {
            return $generator(Scramble::getGeneratorConfig(Scramble::DEFAULT_API));
        } finally {
            config(['app.name' => $name, 'database.default' => $connection]);
            URL::forceRootUrl(null);
            URL::forceScheme(null);
        }
    }

    /**
     * @param  array<string, mixed>  $document
     */
    public static function toYaml(array $document): string
    {
        return Yaml::dump($document, 20, 2, Yaml::DUMP_EMPTY_ARRAY_AS_SEQUENCE | Yaml::DUMP_MULTI_LINE_LITERAL_BLOCK | Yaml::DUMP_OBJECT_AS_MAP);
    }
}
