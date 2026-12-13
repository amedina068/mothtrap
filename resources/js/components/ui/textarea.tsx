import * as React from "react"
import { cn } from "@/lib/utils"

function Textarea({ className, ...props }: React.ComponentProps<"textarea">) {
  return (
    <textarea
      data-slot="textarea"
      className={cn(
        "flex field-sizing-content min-h-16 w-full rounded-md bg-card px-3 py-2 text-base text-foreground shadow-xs inset-ring inset-ring-input outline-none placeholder:text-muted-foreground focus-ring-inset disabled:cursor-not-allowed disabled:bg-muted disabled:text-muted-foreground aria-invalid:inset-ring-destructive sm:text-sm dark:bg-foreground/5",
        className
      )}
      {...props}
    />
  )
}

export { Textarea }
