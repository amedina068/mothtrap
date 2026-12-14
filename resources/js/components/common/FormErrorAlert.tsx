import { useEffect, useRef, useState } from 'react';

type FormErrorAlertProps = {
    /** The `errors` of the Inertia form. A failed submit gives a new object. */
    errors: Partial<Record<string, string>>;
};

/**
 * Put it in a form. After each failed submit, it reads the errors to a
 * screen reader and moves the focus to the first field with an error (the
 * first `aria-invalid` control in page order). The same error after a
 * second submit is read again, because the alert gets new content.
 */
export function FormErrorAlert({ errors }: FormErrorAlertProps) {
    const region = useRef<HTMLDivElement>(null);
    const [shownErrors, setShownErrors] = useState(errors);
    const [round, setRound] = useState(0);
    const messages = Object.values(errors).filter(
        (message): message is string => Boolean(message),
    );

    // A new errors object is a new submit, also with the same messages.
    if (errors !== shownErrors) {
        setShownErrors(errors);
        setRound(round + 1);
    }

    useEffect(() => {
        if (Object.values(errors).some(Boolean)) {
            region.current
                ?.closest('form')
                ?.querySelector<HTMLElement>('[aria-invalid="true"]')
                ?.focus();
        }
    }, [errors]);

    return (
        <div ref={region} role="alert" className="sr-only">
            {messages.length > 0 && <p key={round}>{messages.join(' ')}</p>}
        </div>
    );
}
