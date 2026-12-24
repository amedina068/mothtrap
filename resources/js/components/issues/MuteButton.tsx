import { BellOff, ChevronDown } from 'lucide-react';
import { useRef, useState, type RefObject } from 'react';

import { MuteDialog, muteError } from '@/components/issues/MuteDialog';
import {
    MuteMenuItems,
    type MuteInput,
} from '@/components/issues/MuteMenuItems';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import type { MutationOptions } from '@/hooks/use-mutation';
import { MUTE_UNTIL_WORSE, type IssueStateChange } from '@/lib/issue-state';
import { TOUCH } from '@/lib/touch';

type MuteButtonProps = {
    /** The text of the button, for example "Mute". */
    label: string;
    /** The mute request runs. */
    loading: boolean;
    /** Any request of the toolbar runs. */
    disabled: boolean;
    onMute: (change: IssueStateChange, options?: MutationOptions) => void;
    /** Gets the focus when a mute removes this button. */
    fallbackFocus?: RefObject<HTMLElement | null>;
};

/**
 * "Mute" with one click: the issue is quiet until it gets worse. The menu
 * beside it has the other ends of a mute.
 */
export function MuteButton({
    label,
    loading,
    disabled,
    onMute,
    fallbackFocus,
}: MuteButtonProps) {
    const menuButton = useRef<HTMLButtonElement>(null);
    const [input, setInput] = useState<MuteInput | null>(null);
    const [error, setError] = useState<string>();

    return (
        <>
            <div className="inline-flex">
                <Button
                    size="sm"
                    variant="outline"
                    className={`rounded-r-none ${TOUCH}`}
                    title="Mute until it gets worse"
                    loading={loading}
                    disabled={disabled}
                    onClick={() => onMute(MUTE_UNTIL_WORSE)}
                >
                    {!loading && <BellOff />} {label}
                </Button>
                <DropdownMenu modal={false}>
                    <DropdownMenuTrigger asChild>
                        <Button
                            ref={menuButton}
                            size="sm"
                            variant="outline"
                            className={`-ml-px rounded-l-none px-2 ${TOUCH} pointer-coarse:w-11`}
                            disabled={disabled}
                            aria-label="More mute options"
                        >
                            <ChevronDown />
                        </Button>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="start" className="w-72">
                        <MuteMenuItems
                            onMute={onMute}
                            onAsk={(next) => {
                                setError(undefined);
                                setInput(next);
                            }}
                        />
                    </DropdownMenuContent>
                </DropdownMenu>
            </div>
            <MuteDialog
                input={input}
                onClose={() => setInput(null)}
                processing={disabled}
                error={error}
                onSubmit={(change) =>
                    onMute(change, {
                        onSuccess: () => setInput(null),
                        onError: (errors) => setError(muteError(errors)),
                    })
                }
                onCloseAutoFocus={(event) => {
                    event.preventDefault();
                    (menuButton.current ?? fallbackFocus?.current)?.focus();
                }}
            />
        </>
    );
}
