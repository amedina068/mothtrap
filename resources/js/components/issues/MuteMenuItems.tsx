import {
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
} from '@/components/ui/dropdown-menu';

const MUTE_HOURS = [
    { label: 'For 1 hour', hours: 1 },
    { label: 'For 24 hours', hours: 24 },
    { label: 'For 7 days', hours: 24 * 7 },
];

type MuteMenuItemsProps = {
    /** Gets the end of the mute as an ISO time, or null for no end. */
    onMute: (mutedUntil: string | null) => void;
    /** Opens a date input. Without it, the menu has no "Until a date…" item. */
    onPickDate?: () => void;
};

/**
 * The items of a Mute menu: the note, the presets, "Until a date…" and
 * "Until I unmute it". A preset counts its hours from the time of the click.
 */
export function MuteMenuItems({ onMute, onPickDate }: MuteMenuItemsProps) {
    return (
        <>
            <DropdownMenuLabel className="text-xs font-normal text-muted-foreground">
                A muted issue sends no alert.
            </DropdownMenuLabel>
            {MUTE_HOURS.map(({ label, hours }) => (
                <DropdownMenuItem
                    key={hours}
                    onSelect={() =>
                        onMute(
                            new Date(
                                Date.now() + hours * 3_600_000,
                            ).toISOString(),
                        )
                    }
                >
                    {label}
                </DropdownMenuItem>
            ))}
            {onPickDate && (
                <DropdownMenuItem onSelect={onPickDate}>
                    Until a date…
                </DropdownMenuItem>
            )}
            <DropdownMenuSeparator />
            <DropdownMenuItem onSelect={() => onMute(null)}>
                Until I unmute it
            </DropdownMenuItem>
        </>
    );
}
