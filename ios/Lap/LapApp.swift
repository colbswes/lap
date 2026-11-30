import SwiftUI

@main
struct LapApp: App {
    @State private var library = PhotoLibrary()
    @State private var connection: Connection
    @State private var sender: Sender

    init() {
        let connection = Connection()
        _connection = State(initialValue: connection)
        _sender = State(initialValue: Sender(connection: connection))
    }

    var body: some Scene {
        WindowGroup {
            LibraryView()
                .environment(library)
                .environment(connection)
                .environment(sender)
                .onOpenURL { url in connection.pair(with: url) }
        }
    }
}
