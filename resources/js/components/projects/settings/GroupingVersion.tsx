import { SelectField } from '@/components/common/SelectField';
import { NativeSelectOption } from '@/components/ui/native-select';

type GroupingVersionProps = {
    /** The version as the text of the form. */
    value: string;
    onChange: (version: string) => void;
    error?: string;
    disabled?: boolean;
};

/** The rules that put the events with one cause into one issue. */
export function GroupingVersion({
    value,
    onChange,
    error,
    disabled = false,
}: GroupingVersionProps) {
    return (
        <SelectField
            name="grouping_version"
            id="grouping-version"
            label="Grouping version"
            hint="The version selects the rules that put events with one cause into one issue. Version 2 separates errors that version 1 puts in one issue, for example the errors of functions with no name. If you change the version, the next event of an old error can make a new issue. The old issues stay as they are."
            value={value}
            onChange={(event) => onChange(event.target.value)}
            error={error}
            disabled={disabled}
        >
            <NativeSelectOption value="2">
                Version 2 (new projects)
            </NativeSelectOption>
            <NativeSelectOption value="1">
                Version 1 (older projects)
            </NativeSelectOption>
        </SelectField>
    );
}
