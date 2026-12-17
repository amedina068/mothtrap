import type { Auth } from '@/types/auth';
import type { LegacyNotice, Workspace } from '@/types/projects';
import type { FlashToast } from '@/types/ui';

// Extend ImportMeta interface for Vite...
declare module 'vite/client' {
    interface ImportMetaEnv {
        [key: string]: string | boolean | undefined;
    }

    interface ImportMeta {
        readonly env: ImportMetaEnv;
        readonly glob: <T>(pattern: string) => Record<string, () => Promise<T>>;
    }
}

declare module '@inertiajs/core' {
    export interface InertiaConfig {
        flashDataType: {
            toast?: FlashToast;
        };
        sharedPageProps: {
            name: string;
            auth: Auth;
            sidebarOpen: boolean;
            workspace: Workspace | null;
            /** The banner line when email stays on this server, or null. */
            mail_health: string | null;
            /**
             * The notice of a project that still sends Sentry or Rollbar
             * payloads. Only a project page has it. Null when no notice shows.
             */
            legacy_notice?: LegacyNotice | null;
            [key: string]: unknown;
        };
    }
}
