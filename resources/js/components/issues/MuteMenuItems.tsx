import {
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
} from '@/components/ui/dropdown-menu';
import { MUTE_UNTIL_WORSE, type IssueStateChange } from '@/lib/issue-state';

const MUTE_HOURS = [
    { label: 'For 1 hour', hours: 1 },
    { label: 'For 24 hours', hours: 24 },
    { label: 'For 7 days', hours: 24 * 7 },
];

/** A mute that needs a value from the user. */
export type MuteInput = 'date' | 'events';

type MuteMenuItemsProps = {
    onMute: (change: IssueStateChange) => void;
    /** Opens the dialog that asks for the date or the number of events. */
    onAsk: (input: MuteInput) => void;
};

/**
 * The items of the menu beside a Mute button. The first one is what the button
 * does. A preset counts its hours from the time of the click.
 */
export function MuteMenuItems({ onMute, onAsk }: MuteMenuItemsProps) {
    return (
        <>
            <DropdownMenuLabel className="text-xs font-normal text-muted-foreground">
                A muted issue sends no alert until it comes back.
            </DropdownMenuLabel>
            <DropdownMenuItem onSelect={() => onMute(MUTE_UNTIL_WORSE)}>
                <div className="grid">
                    <span>Until it gets worse</span>
                    <span className="text-xs text-muted-foreground">
                        It comes back when one hour has 10 times the events of
                        its busiest hour, and at least 50.
                    </span>
                </div>
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            {MUTE_HOURS.map(({ label, hours }) => (
                <DropdownMenuItem
                    key={hours}
                    onSelect={() =>
                        onMute({
                            status: 'muted',
                            muted_until: new Date(
                                Date.now() + hours * 3_600_000,
                            ).toISOString(),
                        })
                    }
                >
                    {label}
                </DropdownMenuItem>
            ))}
            <DropdownMenuItem onSelect={() => onAsk('date')}>
                Until a date…
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => onAsk('events')}>
                Until more events…
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem
                onSelect={() => onMute({ status: 'muted', muted_until: null })}
            >
                Until I unmute it
            </DropdownMenuItem>
        </>
    );
}
