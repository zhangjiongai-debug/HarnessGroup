import SwiftUI

/// Follow each content update, but allow scrolling through history between updates.
struct TranscriptScrollView<Update: Equatable, Content: View>: View {
    let update: Update
    @ViewBuilder let content: Content
    @State private var awayFromBottom = false

    var body: some View {
        GeometryReader { viewport in
            ScrollViewReader { proxy in
                ScrollView {
                    content
                        .padding(20)
                        .frame(maxWidth: 880, alignment: .leading)
                        .frame(maxWidth: .infinity)
                        .background {
                            GeometryReader { bounds in
                                Color.clear.onChange(of: bounds.frame(in: .named("chat"))) { old, frame in
                                    if frame.maxY <= viewport.size.height + 40 {
                                        awayFromBottom = false
                                    } else if frame.height == old.height && frame.minY > old.minY {
                                        awayFromBottom = true
                                    } else if !awayFromBottom && frame.height > old.height {
                                        // Lazy rows can settle at their final height after the update.
                                        proxy.scrollTo("chat-end", anchor: .bottom)
                                    }
                                }
                            }
                        }
                    Color.clear.frame(height: 1).id("chat-end")
                }
                .coordinateSpace(name: "chat")
                .onChange(of: update, initial: true) {
                    awayFromBottom = false
                    proxy.scrollTo("chat-end", anchor: .bottom)
                }
                .overlay(alignment: .bottom) {
                    if awayFromBottom {
                        Button {
                            awayFromBottom = false
                            proxy.scrollTo("chat-end", anchor: .bottom)
                        } label: {
                            Image(systemName: "arrow.down").padding(9).background(.regularMaterial, in: Circle())
                        }
                        .buttonStyle(.plain).help("回到最新消息").padding(8)
                    }
                }
            }
        }
    }
}
