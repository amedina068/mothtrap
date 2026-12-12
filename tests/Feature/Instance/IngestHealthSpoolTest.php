<?php

namespace Tests\Feature\Instance;

use App\Support\Instance\IngestHealth;
use Illuminate\Support\Facades\File;
use Tests\TestCase;

/**
 * The spool size must be the size that the Rust ingest counts: only the
 * segment files (`segment-<id>.log`) in the spool folder. The ingest keeps
 * other files there (`cursor`, the `dead-letter/` folder) that do not count
 * toward its limit.
 */
class IngestHealthSpoolTest extends TestCase
{
    private string $spool;

    protected function setUp(): void
    {
        parent::setUp();
        $this->spool = storage_path('framework/testing/ingest-health-spool-'.getmypid());
        File::deleteDirectory($this->spool);
        File::ensureDirectoryExists($this->spool);
        config(['rustybar.ingest.spool_path' => $this->spool, 'rustybar.ingest.spool_max_mb' => 1]);
    }

    protected function tearDown(): void
    {
        File::deleteDirectory($this->spool);
        parent::tearDown();
    }

    public function test_the_spool_counts_only_the_segment_files(): void
    {
        File::put($this->spool.'/segment-00000000000000000001.log', str_repeat('x', 1000));
        File::put($this->spool.'/segment-00000000000000000002.log', str_repeat('x', 500));
        File::put($this->spool.'/cursor', '1 1000');
        File::ensureDirectoryExists($this->spool.'/dead-letter');
        File::put($this->spool.'/dead-letter/00001796983200000000-7c9e6679-7425-44de-944b-e07fc1f90ae7.record', str_repeat('x', 900_000));
        File::put($this->spool.'/segment-notanumber.log', str_repeat('x', 300));

        $spool = app(IngestHealth::class)->spool();

        $this->assertTrue($spool['exists']);
        $this->assertSame(1500, $spool['bytes']);
        $this->assertSame(2, $spool['files']);
        $this->assertSame(round(1500 / 1_048_576, 4), $spool['used_ratio']);
    }

    public function test_a_spool_with_no_segment_is_empty(): void
    {
        File::ensureDirectoryExists($this->spool.'/dead-letter');
        File::put($this->spool.'/dead-letter/00001796983200000000-7c9e6679-7425-44de-944b-e07fc1f90ae7.record', str_repeat('x', 100));

        $spool = app(IngestHealth::class)->spool();

        $this->assertSame(0, $spool['bytes']);
        $this->assertSame(0, $spool['files']);
    }
}
