import * as React from "react"
import { cva, type VariantProps } from "class-variance-authority"
import { cn } from "@/lib/utils"
import { Slot } from "radix-ui"

const badgeVariants = cva(
  "inline-flex w-fit shrink-0 items-center justify-center gap-1 overflow-hidden rounded-md px-2 py-0.5 text-xs font-medium whitespace-nowrap has-[>svg:first-child]:pl-1.5 focus-ring [&>svg]:pointer-events-none [&>svg]:size-3",
  {
    variants: {
      variant: {
        default: "bg-primary text-primary-foreground [a&]:hover:bg-primary/90",
        secondary:
          "bg-secondary text-muted-foreground [a&]:hover:bg-foreground/10",
        destructive:
          "bg-destructive/10 text-destructive inset-ring inset-ring-destructive/20 [a&]:hover:bg-destructive/15",
        "destructive-solid":
          "bg-destructive text-destructive-foreground [a&]:hover:bg-destructive/90",
        success:
          "bg-success/10 text-success inset-ring inset-ring-success/20 [a&]:hover:bg-success/15",
        warning:
          "bg-warning/10 text-warning inset-ring inset-ring-warning/20 [a&]:hover:bg-warning/15",
        info: "bg-info/10 text-info inset-ring inset-ring-info/20 [a&]:hover:bg-info/15",
        outline:
          "text-foreground inset-ring inset-ring-input [a&]:hover:bg-accent [a&]:hover:text-accent-foreground",
        ghost: "[a&]:hover:bg-accent [a&]:hover:text-accent-foreground",
        link: "text-primary underline-offset-4 [a&]:hover:underline",
      },
    },
    defaultVariants: {
      variant: "default",
    },
  }
)

function Badge({
  className,
  variant = "default",
  asChild = false,
  ...props
}: React.ComponentProps<"span"> &
  VariantProps<typeof badgeVariants> & { asChild?: boolean }) {
  const Comp = asChild ? Slot.Root : "span"

  return (
    <Comp
      data-slot="badge"
      data-variant={variant}
      className={cn(badgeVariants({ variant }), className)}
      {...props}
    />
  )
}

export { Badge, badgeVariants }
