import { Head } from '@inertiajs/react';

import { AppearanceTabs } from '@/components/settings/AppearanceTabs';
import SettingsLayout from '@/layouts/SettingsLayout';

export default function Appearance() {
    return (
        <SettingsLayout>
            <Head title="Appearance settings" />

            <div className="flex flex-col gap-8">
                <div className="flex flex-col gap-1">
                    <h1 className="text-xl font-semibold">
                        Appearance settings
                    </h1>
                    <p className="text-muted-foreground sm:text-sm">
                        Choose the theme of rustybar on this device.
                    </p>
                </div>

                <AppearanceTabs />
            </div>
        </SettingsLayout>
    );
}
