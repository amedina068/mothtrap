<?php

// Laravel Boost is a dev dependency. It merges this file with its own
// defaults. The image installs with --no-dev and does not read this file.
return [

    // Claude Code reads CLAUDE.md, and CLAUDE.md imports AGENTS.md. Boost
    // writes its guidelines to AGENTS.md, so CLAUDE.md stays one line.
    'agents' => [
        'claude_code' => [
            'guidelines_path' => 'AGENTS.md',
        ],
    ],

    // rustybar runs as a Docker image, not on Laravel Cloud.
    'guidelines' => [
        'exclude' => ['deployments'],
    ],

];
