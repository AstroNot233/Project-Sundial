/// Compile-time inventory registration for an async event handler.
#[macro_export]
macro_rules! event_handler {
    ($event:ty, $options:expr, $scope:expr, $handler:path $(,)?) => {
        const _: () = {
            struct __AxlauncherInventoryHandler;
            impl $crate::EventHandler<$event> for __AxlauncherInventoryHandler {
                async fn handle(
                    &self,
                    event: &$crate::EventEnvelope<$event>,
                    attempt: $crate::DeliveryAttempt,
                ) -> ::core::result::Result<$crate::HandlerOutcome, $crate::CallbackError> {
                    $handler(event, attempt).await
                }
            }

            $crate::__private::submit! {
                $crate::__private::InventoryEntry::new(
                    $scope,
                    (::core::module_path!(), ::core::file!(), ::core::line!(), ::core::column!()),
                    $options,
                    |options| $crate::Registration::handler::<$event>(
                        options, __AxlauncherInventoryHandler,
                    ),
                )
            }
        };
    };
}

/// Compile-time inventory registration for an async pre-hook or post-hook.
#[macro_export]
macro_rules! hook {
    (pre, $event:ty, $options:expr, $scope:expr, $hook:path $(,)?) => {
        const _: () = {
            struct __AxlauncherInventoryHook;
            impl $crate::PreHook<$event> for __AxlauncherInventoryHook {
                async fn before(
                    &self,
                    event: &$crate::EventEnvelope<$event>,
                ) -> ::core::result::Result<$crate::PreOutcome, $crate::CallbackError> {
                    $hook(event).await
                }
            }

            $crate::__private::submit! {
                $crate::__private::InventoryEntry::new(
                    $scope,
                    (::core::module_path!(), ::core::file!(), ::core::line!(), ::core::column!()),
                    $options,
                    |options| $crate::Registration::pre_hook::<$event>(
                        options, __AxlauncherInventoryHook,
                    ),
                )
            }
        };
    };
    (post, $event:ty, $options:expr, $scope:expr, $hook:path $(,)?) => {
        const _: () = {
            struct __AxlauncherInventoryHook;
            impl $crate::PostHook<$event> for __AxlauncherInventoryHook {
                async fn after(
                    &self,
                    event: &$crate::EventEnvelope<$event>,
                    outcome: $crate::DispatchOutcome,
                ) -> ::core::result::Result<(), $crate::CallbackError> {
                    $hook(event, outcome).await
                }
            }

            $crate::__private::submit! {
                $crate::__private::InventoryEntry::new(
                    $scope,
                    (::core::module_path!(), ::core::file!(), ::core::line!(), ::core::column!()),
                    $options,
                    |options| $crate::Registration::post_hook::<$event>(
                        options, __AxlauncherInventoryHook,
                    ),
                )
            }
        };
    };
}
