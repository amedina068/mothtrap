import { Deferred, router } from '@inertiajs/react';
import { ChevronDown, UserRound } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

import { AssigneeMenuItems } from '@/components/issues/AssigneeMenuItems';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { TOUCH } from '@/lib/touch';
import type { Member } from '@/types/members';

type BulkAssignMenuProps = {
    /** The deferred `members` prop. Undefined until it loads. */
    members: Member[] | undefined;
    /** True while the assign request runs. */
    loading: boolean;
    /** True while any request of the bulk bar runs. */
    disabled: boolean;
    /** Gets the new assignee id, or null to remove the assignee. */
    onAssign: (id: number | null) => void;
};

/**
 * The Assign menu of the bulk bar. If the members do not load, it shows
 * Try again. After a retry that loads them, the focus moves to Assign,
 * because the retry button is gone.
 */
export function BulkAssignMenu({
    members,
    loading,
    disabled,
    onAssign,
}: BulkAssignMenuProps) {
    const button = useRef<HTMLButtonElement>(null);
    const [retriesLoaded, setRetriesLoaded] = useState(0);

    useEffect(() => {
        if (retriesLoaded > 0) {
            button.current?.focus();
        }
    }, [retriesLoaded]);

    return (
        <Deferred
            data="members"
            fallback={
                <Button size="sm" variant="outline" className={TOUCH} loading>
                    Assign
                </Button>
            }
            rescue={({ reloading }) => (
                <p
                    role="status"
                    className="flex items-center gap-x-1 text-sm text-muted-foreground"
                >
                    The members did not load.
                    <Button
                        variant="link"
                        size="sm"
                        className={`px-1 ${TOUCH}`}
                        loading={reloading}
                        onClick={() =>
                            router.reload({
                                only: ['members'],
                                onSuccess: () =>
                                    setRetriesLoaded((count) => count + 1),
                            })
                        }
                    >
                        Try again
                    </Button>
                </p>
            )}
        >
            <DropdownMenu modal={false}>
                <DropdownMenuTrigger asChild>
                    <Button
                        ref={button}
                        size="sm"
                        variant="outline"
                        className={TOUCH}
                        loading={loading}
                        disabled={disabled}
                    >
                        {!disabled && <UserRound />} Assign
                        <ChevronDown />
                    </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent
                    align="start"
                    className="max-h-72 w-56 overflow-y-auto"
                >
                    <AssigneeMenuItems
                        members={members ?? []}
                        current={null}
                        removable
                        onAssign={onAssign}
                    />
                </DropdownMenuContent>
            </DropdownMenu>
        </Deferred>
    );
}
