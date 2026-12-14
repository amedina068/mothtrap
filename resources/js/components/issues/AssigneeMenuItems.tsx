import {
    DropdownMenuItem,
    DropdownMenuRadioGroup,
    DropdownMenuRadioItem,
    DropdownMenuSeparator,
} from '@/components/ui/dropdown-menu';
import type { Member } from '@/types/members';

type AssigneeMenuItemsProps = {
    members: Member[];
    /** The id of the current assignee, or null. */
    current: number | null;
    /** Gets the new assignee id, or null to remove the assignee. */
    onAssign: (id: number | null) => void;
    /** Shows "Remove the assignee". By default only when there is one. */
    removable?: boolean;
};

/** The items of an Assign menu: one radio item for each member. */
export function AssigneeMenuItems({
    members,
    current,
    onAssign,
    removable = current !== null,
}: AssigneeMenuItemsProps) {
    return (
        <>
            <DropdownMenuRadioGroup
                value={current === null ? '' : String(current)}
                onValueChange={(id) => onAssign(Number(id))}
            >
                {members.map((member) => (
                    <DropdownMenuRadioItem
                        key={member.id}
                        value={String(member.id)}
                    >
                        <span className="truncate">{member.name}</span>
                    </DropdownMenuRadioItem>
                ))}
            </DropdownMenuRadioGroup>
            {removable && (
                <>
                    <DropdownMenuSeparator />
                    <DropdownMenuItem onSelect={() => onAssign(null)}>
                        Remove the assignee
                    </DropdownMenuItem>
                </>
            )}
        </>
    );
}
