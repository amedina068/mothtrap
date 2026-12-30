import { Check, ChevronsUpDown } from 'lucide-react';
import { useId, useState } from 'react';

import { FieldShell } from '@/components/common/Field';
import { Button } from '@/components/ui/button';
import {
    Command,
    CommandEmpty,
    CommandGroup,
    CommandInput,
    CommandItem,
    CommandList,
} from '@/components/ui/command';
import {
    Popover,
    PopoverContent,
    PopoverTrigger,
} from '@/components/ui/popover';
import { cn } from '@/lib/utils';

type ReleaseComboboxProps = {
    /** The release of the URL. */
    value: string | null;
    /**
     * The newest releases and the active one. Undefined while they load or
     * when they failed.
     */
    releases: string[] | undefined;
    /** The text of the button while `releases` is undefined. */
    emptyText: string;
    onChange: (release: string | null) => void;
};

const ITEM = 'pointer-coarse:min-h-10';

/**
 * The release filter. A project can have many releases, so the list has a
 * search box. The server keeps the active release as a choice, also when it
 * is older than the newest releases.
 */
export function ReleaseCombobox({
    value,
    releases,
    emptyText,
    onChange,
}: ReleaseComboboxProps) {
    const id = useId();
    const [open, setOpen] = useState(false);
    const [typed, setTyped] = useState('');
    // A release that is not one of the choices: an older one.
    const other =
        typed.trim() !== '' && !(releases ?? []).includes(typed.trim())
            ? typed.trim()
            : null;
    const text =
        releases === undefined && value === null
            ? emptyText
            : (value ?? 'All releases');

    /** The next open starts with the full list. */
    function changeOpen(next: boolean): void {
        setOpen(next);

        if (!next) {
            setTyped('');
        }
    }

    function choose(release: string | null): void {
        changeOpen(false);

        if (release !== value) {
            onChange(release);
        }
    }

    return (
        <FieldShell id={id} label="Release">
            {(control) => (
                <Popover open={open} onOpenChange={changeOpen}>
                    <PopoverTrigger asChild>
                        <Button
                            {...control}
                            variant="outline"
                            // The name says the value, as a select does.
                            aria-label={`Release ${text}`}
                            disabled={releases === undefined}
                            className="w-full min-w-0 justify-between font-normal md:w-44"
                        >
                            <span className="truncate">{text}</span>
                            <ChevronsUpDown
                                aria-hidden="true"
                                className="text-muted-foreground"
                            />
                        </Button>
                    </PopoverTrigger>
                    <PopoverContent
                        align="start"
                        className="w-(--radix-popover-trigger-width) min-w-56 p-0"
                    >
                        <Command>
                            <CommandInput
                                aria-label="Find a release"
                                placeholder="Find a release"
                                value={typed}
                                onValueChange={setTyped}
                            />
                            <CommandList>
                                <CommandEmpty>No release matches.</CommandEmpty>
                                <CommandGroup>
                                    <CommandItem
                                        value="All releases"
                                        className={ITEM}
                                        onSelect={() => choose(null)}
                                    >
                                        <Check
                                            aria-hidden="true"
                                            className={cn(
                                                value !== null && 'invisible',
                                            )}
                                        />
                                        All releases
                                    </CommandItem>
                                    {(releases ?? []).map((release) => (
                                        <CommandItem
                                            key={release}
                                            value={release}
                                            className={ITEM}
                                            onSelect={() => choose(release)}
                                        >
                                            <Check
                                                aria-hidden="true"
                                                className={cn(
                                                    value !== release &&
                                                        'invisible',
                                                )}
                                            />
                                            <span className="truncate">
                                                {release}
                                            </span>
                                        </CommandItem>
                                    ))}
                                    {other !== null && (
                                        <CommandItem
                                            value={other}
                                            className={ITEM}
                                            onSelect={() => choose(other)}
                                        >
                                            <Check
                                                aria-hidden="true"
                                                className="invisible"
                                            />
                                            <span className="truncate">
                                                Use the release {other}
                                            </span>
                                        </CommandItem>
                                    )}
                                </CommandGroup>
                            </CommandList>
                        </Command>
                    </PopoverContent>
                </Popover>
            )}
        </FieldShell>
    );
}
